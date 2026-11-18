//! The player a login enters with: from the save-wait cache, or from dbgate.

use std::sync::Arc;

use open_shen_data::{DataVersion, SealedBlob};
use open_shen_ecs::prelude::SaveEnvelope;
use open_shen_transport::catalogue::dbgate;
use open_shen_transport::proto::LoadPlayerReq;
use open_shen_transport::{Broker, Context};
use open_shen_types::{Retcode, Uid, UnixMillis};
use tracing::debug;

use super::driver::LoginError;
use crate::save::envelope::open_player;
use crate::save::wait::SaveWaitCache;

pub(crate) struct LoadedPlayer {
    pub envelope: Arc<SaveEnvelope>,
    pub version: DataVersion,
    pub created_at: UnixMillis,
    pub is_new: bool,
    /// Loaded from the save-wait cache, whose entry goes as the player enters the world.
    pub from_wait: bool,
}

/// The save-wait entry when there is one: dbgate may still hold the older row.
pub(crate) async fn load(
    broker: &Broker,
    waits: &SaveWaitCache,
    uid: Uid,
) -> Result<LoadedPlayer, LoginError> {
    if let Some(entry) = waits.get(uid) {
        return Ok(LoadedPlayer {
            envelope: entry.envelope,
            version: entry.version,
            created_at: entry.created_at,
            is_new: false,
            from_wait: true,
        });
    }
    let request = LoadPlayerReq {
        uid: uid.0,
        ..LoadPlayerReq::default()
    };
    let route = broker.route(&dbgate::PLAYER_LOAD);
    let rsp = broker
        .request(&route, &request, &Context::for_player(uid))
        .await?;
    if rsp.retcode != Retcode::SUCC.0 {
        return Err(LoginError::LoadRefused(rsp.retcode));
    }
    if !rsp.blocks.is_empty() || rsp.next_block_id != 0 {
        debug!(
            "block rows of {} are left unloaded until groups exist",
            uid.0
        );
    }
    let created_at = UnixMillis(rsp.created_at_ms);
    if !rsp.exists {
        return Ok(LoadedPlayer {
            envelope: Arc::default(),
            version: DataVersion(0),
            created_at,
            is_new: true,
            from_wait: false,
        });
    }
    let blob = SealedBlob::from_stored(rsp.blob);
    let opened = tokio::task::spawn_blocking(move || open_player(uid, &blob)).await;
    let envelope = opened.map_err(|_| LoginError::DecodeTask)??;
    Ok(LoadedPlayer {
        envelope: Arc::new(envelope),
        version: DataVersion(rsp.data_version),
        created_at,
        is_new: false,
        from_wait: false,
    })
}
