//! Leaving a world and saving players: the one leave path, immediate saves and the saver.

pub mod cadence;
pub mod envelope;
pub mod offline;
pub mod queue;
pub mod shutdown;
mod state;
pub mod wait;

use std::sync::Arc;

use open_shen_data::DataVersion;
use open_shen_ecs::prelude::{Component, HandlerCtx, PlayerIndex, WallClock, World};
use open_shen_proto::game::PlayerLogoutReq;
use open_shen_transport::proto::{PlayerPresence, PlayerStatus};
use open_shen_transport::tunnel::CloseReason;
use open_shen_types::Uid;
use tracing::{debug, error, info};

pub use state::Backoff;

use crate::login::OnlineEntry;
use crate::login::node::{publish_status, status};
use crate::runtime::{WorldCx, defer};
use cadence::LastSave;
use queue::{AggregateKey, ProfileSummary, SaveJob};
use wait::SaveWaitEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    /// Tunnel closed or ping timeout; saved, then held for the reconnect grace.
    Disconnect(CloseReason),
    GraceExpired,
    Logout,
    /// Node, admin or a re-announce conflict.
    Kick(CloseReason),
    /// dbgate holds a newer save than any this server sent.
    ForeignWrite,
    Shutdown,
}

/// Runtime only: the version loaded, raised by one with every save.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveVersions {
    pub player: DataVersion,
}

/// Takes the player out of this world for `reason`; every logout, kick and disconnect ends here.
pub fn leave_world(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let login = cx.env().login.clone();
    match reason {
        LeaveReason::GraceExpired if cx.is_attached(uid) => return,
        LeaveReason::Disconnect(_) if !login.config.reconnect_grace().is_zero() => {
            return hold(cx, uid);
        }
        _ => {}
    }
    login.cancel_hold(uid);
    let versions = cx
        .world
        .get::<SaveVersions>(player)
        .copied()
        .unwrap_or_default();
    let extracted = cx.registry.extract_player(cx.world, uid);
    if cx.world.get_entity(player).is_ok() {
        cx.world.despawn(player);
    }
    close_session(cx, uid, reason);
    let online = login.locator.remove_from(uid, cx.id());
    let key = AggregateKey::Player(uid);
    let (version, envelope) = match (extracted, reason) {
        (Ok(_), LeaveReason::ForeignWrite) | (Err(_), LeaveReason::ForeignWrite) => {
            return published_offline(cx, uid, online);
        }
        (Ok(envelope), _) => {
            let (version, envelope) = (DataVersion(versions.player.0 + 1), Arc::new(envelope));
            cx.env().saves.submit(SaveJob {
                key,
                version,
                envelope: envelope.clone(),
                summary: ProfileSummary::default(),
            });
            (version, envelope)
        }
        (Err(error), _) => {
            error!(
                "player {} left unsaved, its progress since the last save is lost: {error}",
                uid.0
            );
            // Until an earlier save still queued lands, no other game may load the player.
            let Some(pending) = cx.env().saves.latest(key) else {
                return published_offline(cx, uid, online);
            };
            (pending.version, pending.envelope)
        }
    };
    info!("player {} left: {reason:?}", uid.0);
    let Some(online) = online else {
        return;
    };
    let waiting = SaveWaitEntry {
        epoch: online.epoch,
        version,
        envelope,
        account: online.account,
        created_at: online.created_at,
    };
    login.waits.insert(uid, waiting);
    let status = node_status(uid, PlayerPresence::SAVE_WAIT, &online);
    publish_status(cx.env(), status);
}

/// Saves now, whatever the cadence says; nothing is sent for a player without a restore.
pub fn save_now(cx: &mut WorldCx<'_>, uid: Uid) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };
    let outcome = match cx.registry.snapshot_player(cx.world, player) {
        Ok(outcome) => outcome,
        Err(error) => {
            error!("player {} could not be saved: {error}", uid.0);
            return;
        }
    };
    let now = cx.world.resource::<WallClock>().now();
    let mut entity = cx.world.entity_mut(player);
    let mut versions = entity.get::<SaveVersions>().copied().unwrap_or_default();
    versions.player.0 += 1;
    entity.insert((versions, LastSave(now)));
    cx.env().saves.submit(SaveJob {
        key: AggregateKey::Player(uid),
        version: versions.player,
        envelope: Arc::new(outcome.envelope),
        summary: ProfileSummary::default(),
    });
}

/// The official reconnect hold: saved at once, kept in the world until the grace runs out.
fn hold(cx: &mut WorldCx<'_>, uid: Uid) {
    cx.detach(uid);
    save_now(cx, uid);
    let login = cx.env().login.clone();
    login.locator.set_session(uid, None);
    if let Some(world) = login.locator.world_of(uid) {
        login.hold(uid, world);
    }
    debug!("player {} disconnected, held for reconnect", uid.0);
}

fn close_session(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason) {
    let Some(session) = cx.detach(uid) else {
        return;
    };
    let close = match reason {
        LeaveReason::Kick(close) => close,
        LeaveReason::Shutdown => CloseReason::ServerShutdown,
        LeaveReason::Logout => CloseReason::ClientClose,
        LeaveReason::ForeignWrite => CloseReason::ServerKick,
        LeaveReason::Disconnect(_) | LeaveReason::GraceExpired => return,
    };
    cx.env().sessions.kick_session(&session, close);
}

/// Nothing of this player will be saved, so node may log it in anywhere.
fn published_offline(cx: &mut WorldCx<'_>, uid: Uid, online: Option<OnlineEntry>) {
    if let Some(online) = online {
        let status = node_status(uid, PlayerPresence::OFFLINE, &online);
        publish_status(cx.env(), status);
    }
}

fn node_status(uid: Uid, presence: PlayerPresence, online: &OnlineEntry) -> PlayerStatus {
    status(uid, presence, online.epoch, None)
}

/// `PlayerLogoutReq` gets no response, as the official handler sends none.
pub(crate) fn on_logout(world: &mut World, ctx: &HandlerCtx, _: PlayerLogoutReq) {
    let uid = ctx.uid;
    defer(world, move |cx| leave_world(cx, uid, LeaveReason::Logout));
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::{
        PartError, PersistEntry, PersistScope, PlayerPhase, Registrar, SchemaVersion,
        changed_on_root,
    };
    use open_shen_transport::Request;
    use open_shen_transport::proto::{
        CommitOutcome, LoginCommitRsp, SavePlayerReq, SavePlayerRsp, SaveResult,
    };
    use open_shen_transport::tunnel::OutboundBatch;
    use open_shen_types::{AccountId, Retcode, UnixMillis};

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::LoginEpoch;
    use crate::runtime::testing::{Harness, LEVEL, login_registry, until};

    const UID: u32 = 10001;

    async fn harness(reconnect_grace_ms: u64) -> Harness {
        let config = LoginSaveConfig {
            reconnect_grace_ms,
            ..LoginSaveConfig::default()
        };
        Harness::new(login_registry(), config).await
    }

    async fn written(request: Request<SavePlayerReq, SavePlayerRsp>) -> u32 {
        let version = request.message.data_version;
        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::WRITTEN,
            stored_data_version: version,
            ..SavePlayerRsp::default()
        };
        request.reply(&reply).await.unwrap();
        version
    }

    fn close(harness: &Harness, session: u32) {
        let mut batch = OutboundBatch::default();
        batch.session_close(harness.gate.key(session).session, CloseReason::ClientClose);
        harness.gate.tx.send(batch).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_saves_at_once_and_logs_out_after_the_hold() {
        let mut harness = harness(2_000).await;
        harness.log_in_new(7, UID).await;
        close(&harness, 7);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        assert!(
            harness
                .env
                .login
                .locator
                .get(Uid(UID))
                .unwrap()
                .session
                .is_none()
        );
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        assert!(harness.env.login.locator.get(Uid(UID)).is_none());
        assert_eq!(written(harness.dbgate.next_save().await).await, 2);
        let offline = harness.node.next_status().await;
        assert_eq!(
            (offline.uid, offline.presence),
            (UID, PlayerPresence::OFFLINE)
        );
        assert!(harness.env.login.waits.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_login_within_the_grace_rebinds_instead_of_loading() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        close(&harness, 7);
        written(harness.dbgate.next_save().await).await;
        harness.start_login(8, UID);
        harness.node.commit().await;
        let (rsp, _) = harness.gate.login_rsp(8).await;
        assert_eq!((rsp.is_new_player, rsp.player_data_version), (false, 1));
        let online = harness.env.login.locator.get(Uid(UID)).unwrap();
        assert_eq!(online.session.unwrap().key, harness.gate.key(8));
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(load.await.is_err(), "a rebind loads nothing");
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn logout_closes_with_client_close() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 2);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ClientClose);
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn a_foreign_write_extracts_without_saving() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        let world = harness.world(UID);
        let leave = |cx: &mut WorldCx<'_>| leave_world(cx, Uid(UID), LeaveReason::ForeignWrite);
        world.run(leave).await.unwrap();
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        assert!(harness.env.login.locator.get(Uid(UID)).is_none());
        let gone = world
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(UID)).is_none())
            .await
            .unwrap();
        assert!(gone);
        let save = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_save());
        assert!(save.await.is_err(), "nothing was saved");
    }

    /// Present on a player whose next snapshot fails.
    #[derive(Component)]
    struct Unsavable;

    const UNSAVABLE: PersistEntry = PersistEntry {
        tag: "game/test-unsavable",
        scope: PersistScope::Player,
        schema: SchemaVersion(1),
        steps: &[],
        changed: changed_on_root::<Unsavable>,
        save: |cx, _| match cx.root().get::<Unsavable>() {
            Some(_) => Err(PartError::Invalid("unsavable")),
            None => Ok(()),
        },
        load: |_, _| Ok(()),
    };

    #[tokio::test(start_paused = true)]
    async fn a_failed_extract_waits_for_the_save_still_in_flight() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.persist(UNSAVABLE);
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
        harness.log_in_new(7, UID).await;
        let world = harness.world(UID);
        world.run(|cx| save_now(cx, Uid(UID))).await.unwrap();
        let in_flight = harness.dbgate.next_save().await;
        let break_it = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            cx.world.entity_mut(player).insert(Unsavable);
        };
        world.run(break_it).await.unwrap();
        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 2);
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        assert_eq!(written(in_flight).await, 1);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unsaved_leave_while_entering_from_save_wait_still_goes_offline() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.persist(UNSAVABLE);
        registrar.on_player(PlayerPhase::Login, |world, player| {
            world.entity_mut(player).insert(Unsavable);
        });
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
        harness.env.saves.submit(SaveJob {
            key: AggregateKey::Player(Uid(UID)),
            version: DataVersion(4),
            envelope: Arc::default(),
            summary: ProfileSummary::default(),
        });
        let in_flight = harness.dbgate.next_save().await;
        let waiting = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: DataVersion(4),
            envelope: Arc::default(),
            account: AccountId(UID),
            created_at: UnixMillis(42),
        };
        harness.env.login.waits.insert(Uid(UID), waiting);
        harness.start_login(7, UID);
        let commit = harness.node.next_commit().await;
        crate::login::node::kick(&harness.env, Uid(UID), CloseReason::ServerKick);
        let reply = LoginCommitRsp {
            outcome: CommitOutcome::COMMITTED,
            current_epoch: 7,
            ..LoginCommitRsp::default()
        };
        commit.reply(&reply).await.unwrap();
        let save_wait = harness.node.next_status().await;
        assert_eq!(
            (save_wait.presence, save_wait.login_epoch),
            (PlayerPresence::SAVE_WAIT, 7)
        );
        until(|| harness.env.login.load() == 0).await;
        assert_eq!(written(in_flight).await, 4);
        let offline = harness.node.next_status().await;
        assert_eq!(
            (offline.presence, offline.login_epoch),
            (PlayerPresence::OFFLINE, 7)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_kick_closes_with_its_reason_and_saves() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        crate::login::node::kick(&harness.env, Uid(UID), CloseReason::ServerKillClient);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKillClient);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
    }
}
