//! The player a login enters with: from the save-wait cache, or from dbgate.

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_data::{DataVersion, SealedBlob};
use open_shen_ecs::prelude::SaveEnvelope;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::{BlockData, LoadBlocksReq, LoadPlayerReq};
use open_shen_transport::{Broker, Context};
use open_shen_types::{BlockId, Retcode, Uid, UnixMillis};

use super::driver::LoginError;
use crate::save::envelope::{BlockGroups, EnvelopeError, open_block, open_player};
use crate::save::wait::{BlockCoverage, SaveWaitCache, WaitingBlock};

pub(crate) struct LoadedPlayer {
    pub envelope: Arc<SaveEnvelope>,
    pub version: DataVersion,
    pub blocks: BTreeMap<BlockId, LoadedBlock>,
    pub created_at: UnixMillis,
    pub is_new: bool,
    /// The save-wait entry's version, whose entry goes as the player enters the world.
    pub from_wait: Option<DataVersion>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct LoadedBlock {
    pub version: DataVersion,
    pub groups: BlockGroups,
    /// Emptied over a row dbgate still holds, which the first save has to overwrite.
    pub dirty: bool,
}

/// The save-wait entry when there is one: dbgate may still hold older rows.
pub(crate) async fn load(
    broker: &Broker,
    waits: &SaveWaitCache,
    uid: Uid,
    context: &Context,
) -> Result<LoadedPlayer, LoginError> {
    let Some(entry) = waits.get(uid) else {
        return from_dbgate(broker, uid, context).await;
    };
    let mut loaded = match &entry.envelope {
        Some(envelope) => LoadedPlayer {
            envelope: envelope.clone(),
            version: entry.version,
            blocks: BTreeMap::new(),
            created_at: entry.created_at,
            is_new: false,
            from_wait: None,
        },
        None => from_dbgate(broker, uid, context).await?,
    };
    loaded.from_wait = Some(entry.version);
    match entry.coverage {
        BlockCoverage::Every => loaded.blocks.clear(),
        BlockCoverage::Unacked if entry.envelope.is_some() => {
            let rows = block_pages(broker, uid, Vec::new(), 0, context).await?;
            loaded.blocks = open_blocks(uid, rows).await?;
        }
        BlockCoverage::Unacked => {}
    }

    overlay_waiting(&mut loaded.blocks, &entry.blocks);
    Ok(loaded)
}

async fn from_dbgate(
    broker: &Broker,
    uid: Uid,
    context: &Context,
) -> Result<LoadedPlayer, LoginError> {
    let request = LoadPlayerReq {
        uid: uid.0,
        ..LoadPlayerReq::default()
    };
    let route = broker.route(&dbgate::PLAYER_LOAD);
    let rsp = broker.request(&route, &request, context).await?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(LoginError::LoadRefused(rsp.retcode));
    }
    let created_at = UnixMillis(rsp.created_at_ms);
    let rows = match rsp.next_block_id {
        0 => rsp.blocks,
        next => block_pages(broker, uid, rsp.blocks, next, context).await?,
    };
    if !rsp.exists {
        return Ok(LoadedPlayer {
            envelope: Arc::default(),
            version: DataVersion(0),
            blocks: versions_only(rows),
            created_at,
            is_new: true,
            from_wait: None,
        });
    }
    let blocks = open_blocks(uid, rows).await?;
    let blob = SealedBlob::from_stored(rsp.blob);
    let opened = tokio::task::spawn_blocking(move || open_player(uid, &blob)).await;
    let envelope = opened.map_err(|_| LoginError::DecodeTask)??;
    Ok(LoadedPlayer {
        envelope: Arc::new(envelope),
        version: DataVersion(rsp.data_version),
        blocks,
        created_at,
        is_new: false,
        from_wait: None,
    })
}

/// `R.dbgate.block.load` from `after` on, a page at a time, until the cursor comes back 0.
async fn block_pages(
    broker: &Broker,
    uid: Uid,
    mut rows: Vec<BlockData>,
    mut after: u32,
    context: &Context,
) -> Result<Vec<BlockData>, LoginError> {
    let route = broker.route(&dbgate::BLOCK_LOAD);
    loop {
        let request = LoadBlocksReq {
            uid: uid.0,
            after_block_id: after,
            ..LoadBlocksReq::default()
        };
        let rsp = broker.request(&route, &request, context).await?;
        if rsp.retcode != Retcode::SUCC.0 {
            return Err(LoginError::LoadRefused(rsp.retcode));
        }

        rows.extend(rsp.blocks);
        if rsp.next_block_id == 0 {
            return Ok(rows);
        }
        after = rsp.next_block_id;
    }
}

async fn open_blocks(
    uid: Uid,
    rows: Vec<BlockData>,
) -> Result<BTreeMap<BlockId, LoadedBlock>, LoginError> {
    let opened = tokio::task::spawn_blocking(move || {
        let mut blocks = BTreeMap::new();
        for row in rows {
            let blob = SealedBlob::from_stored(row.blob);
            let loaded = LoadedBlock {
                version: DataVersion(row.data_version),
                groups: open_block(uid, &blob)?,
                dirty: false,
            };
            blocks.insert(BlockId(row.block_id), loaded);
        }

        Ok::<_, EnvelopeError>(blocks)
    });
    Ok(opened.await.map_err(|_| LoginError::DecodeTask)??)
}

/// Rows a lost player save left behind: a new player starts them empty and saves over them.
fn versions_only(rows: Vec<BlockData>) -> BTreeMap<BlockId, LoadedBlock> {
    let mut blocks = BTreeMap::new();
    for row in rows {
        let emptied = LoadedBlock {
            version: DataVersion(row.data_version),
            groups: BlockGroups::new(),
            dirty: true,
        };
        blocks.insert(BlockId(row.block_id), emptied);
    }
    blocks
}

/// Waiting saves are newer than the rows dbgate answered with.
fn overlay_waiting(
    blocks: &mut BTreeMap<BlockId, LoadedBlock>,
    waiting: &BTreeMap<BlockId, WaitingBlock>,
) {
    for (block, saved) in waiting {
        let stale = blocks
            .get(block)
            .is_none_or(|loaded| loaded.version < saved.version);
        if stale {
            let loaded = LoadedBlock {
                version: saved.version,
                groups: BlockGroups::clone(&saved.groups),
                dirty: false,
            };
            blocks.insert(*block, loaded);
        }
    }
}
