//! Leaving a world and saving players: the one leave path, immediate saves and the saver.

pub mod cadence;
pub mod envelope;
pub mod offline;
pub mod queue;
pub mod retired;
pub mod shutdown;
mod state;
pub mod wait;

use std::collections::BTreeMap;
use std::sync::Arc;

use open_shen_data::DataVersion;
use open_shen_ecs::prelude::{
    Component, Entity, HandlerCtx, PersistError, PlayerIndex, SaveEnvelope, WallClock, World,
    WorldKind,
};
use open_shen_player_core::basic;
use open_shen_proto::game::{PlayerForceExitReq, PlayerForceExitRsp, PlayerLogoutReq};
use open_shen_transport::proto::{PlayerPresence, PlayerStatus};
use open_shen_transport::tunnel::CloseReason;
use open_shen_types::{BlockId, Uid};
use open_shen_world_group::persist::{BlockStore, DirtyBlock, collect_dirty_blocks};
use open_shen_world_scene::enter::{LoginEnter, LoginEnterKind, begin_login_enter};
use open_shen_world_scene::peer::assign_peer;
use tracing::{debug, error, info, warn};

pub use state::Backoff;

use crate::coop::{self, Target};
use crate::login::node::{publish_status, status, went_offline};
use crate::login::{OnlineEntry, PendingTransfer};
use crate::multi::mp;
use crate::runtime::{Laps, Route, RuntimeEnv, SessionRef, WorldCx, WorldKey, defer};
use cadence::LastSave;
use queue::{AfterAck, AggregateKey, ProfileSummary, SaveBody, SaveJob};
use wait::{BlockCoverage, SaveWaitEntry, WaitingBlock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    /// Tunnel closed or ping timeout, saved and then held for the reconnect grace.
    Disconnect(CloseReason),
    GraceExpired,
    Logout,
    /// Never held: node, admin, a re-announce conflict or a world-scene kick (speed, full world).
    Kick(CloseReason),
    /// dbgate holds a newer save than any this server sent.
    ForeignWrite,
    Shutdown,
    /// The session stays open, re-pointed at the target once the saves are acknowledged.
    Transfer(Target),
}

impl LeaveReason {
    /// A shutdown or a lost save is no player's quit, so no play bans for it (agent pick).
    pub fn forgives_quit(self) -> bool {
        matches!(self, Self::Shutdown | Self::ForeignWrite)
    }
}

/// Runtime only: the versions loaded, each raised by one with every save of its row.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct SaveVersions {
    pub player: DataVersion,
    pub blocks: BTreeMap<BlockId, DataVersion>,
}

/// Runtime only: held again after an aborted leave, so its next aborted grace expiry goes unsaved.
#[derive(Component)]
struct HeldAgain;

/// What a leave does when the snapshot after the `Leaving` hooks fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnAbort {
    /// The player stays, session and all, and enters its scene again.
    Reenter,
    /// Once more, then the player goes unsaved so the world can stop.
    RetryOnce,
}

/// Takes the player out of this world for `reason`, the end of every logout, kick and disconnect.
pub fn leave_world(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason) {
    leave(cx, uid, reason, OnAbort::Reenter);
}

/// `leave_world` while stopping: retries an aborted extract once, reports an unsaved player lost.
pub(crate) fn leave_stopping_world(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason) {
    leave(cx, uid, reason, OnAbort::RetryOnce);
}

fn leave(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason, on_abort: OnAbort) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    if matches!(reason, LeaveReason::Disconnect(_)) {
        on_disconnect(cx, uid);
    }

    let login = cx.env().login.clone();
    match reason {
        LeaveReason::GraceExpired if cx.is_attached(uid) => return,
        LeaveReason::Disconnect(_) if !login.config.reconnect_grace().is_zero() => {
            return hold(cx, uid, player);
        }
        _ => {}
    }

    #[cfg(all(feature = "world-play", feature = "feature-activity"))]
    crate::seam::activity::hide_and_seek::punish_leaver(cx.world, uid, reason);

    let mut laps = Laps::start();
    if cx.key() == own_big_world(uid) && cx.players() > 1 {
        coop::dissolve(cx, reason);
    }

    laps.lap("dissolve");
    let mut versions = cx
        .world
        .get::<SaveVersions>(player)
        .cloned()
        .unwrap_or_default();
    let held_again =
        reason == LeaveReason::GraceExpired && cx.world.get::<HeldAgain>(player).is_some();
    let after_ack = offline::after_ack(cx.world, player);
    let unlisting = mp::unlisting(cx.world, player);
    let summary = row_summary(cx.world, player);
    let Some(extracted) = extract_leaver(cx, uid, reason, on_abort, held_again) else {
        return;
    };

    laps.lap("extract");
    // The `Leaving` hooks' notifies to the leaver go before its session does.
    cx.flush();
    laps.lap("flush");
    login.cancel_hold(uid);
    if let Some(version) = unlisting {
        mp::on_leave(cx.world, uid, version);
    }

    if cx.world.get_entity(player).is_ok() {
        cx.world.despawn(player);
    }

    coop::left(cx.world, cx.key(), uid);
    let transferring = close_session(cx, uid, reason);
    let online = login.locator.remove_from(uid, cx.id());
    if reason == LeaveReason::ForeignWrite {
        return published_offline(cx, uid, online);
    }

    laps.lap("despawn");
    // The `Leaving` hooks only queue: daily tasks' unregister has to clear its groups first.
    cx.settle();
    laps.lap("settle");
    submit_dirty_blocks(cx, uid, &mut versions);
    match extracted {
        Ok(envelope) => submit_player(
            cx,
            uid,
            SaveJob {
                key: AggregateKey::Player(uid),
                version: DataVersion(versions.player.0 + 1),
                body: SaveBody::Player { envelope: Arc::new(envelope), summary },
                after_ack,
            },
        ),
        Err(error) => {
            if on_abort == OnAbort::RetryOnce || held_again {
                let key = AggregateKey::Player(uid);
                cx.env().saves.report_lost(key, versions.player);
            }
            error!(
                "player {} left unsaved, its progress since the last save is lost: {error}",
                uid.0
            );
        }
    }

    laps.lap("saves");
    debug!("leave of {} took {:?}: {laps}", uid.0, laps.total());
    info!("player {} left: {reason:?}", uid.0);
    finish_leave(cx, uid, reason, online, transferring, &versions);
}

/// The leaver's snapshot, or `None` when the leave aborted and the player stays.
fn extract_leaver(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    reason: LeaveReason,
    on_abort: OnAbort,
    held_again: bool,
) -> Option<Result<SaveEnvelope, PersistError>> {
    let extracted = match (cx.registry.extract_player(cx.world, uid), on_abort) {
        // A foreign write saves nothing, so a failed snapshot changes nothing for it.
        (extracted, _) if reason == LeaveReason::ForeignWrite => extracted,
        // A kick (node may have handed the uid on) and a second held abort go ahead unsaved.
        (Err(PersistError::LeaveAborted { player, source }), OnAbort::Reenter)
            if !matches!(reason, LeaveReason::Kick(_)) && !held_again =>
        {
            reenter(cx, uid, player, reason, &source);
            return None;
        }
        (Err(PersistError::LeaveAborted { source, .. }), OnAbort::RetryOnce) => {
            warn!("player {} could not leave, retrying once: {source}", uid.0);
            cx.registry.extract_player(cx.world, uid)
        }
        (extracted, _) => extracted,
    };

    Some(extracted)
}

/// Starts the transfer or enters save-wait once the leaver's saves are submitted.
fn finish_leave(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    reason: LeaveReason,
    online: Option<OnlineEntry>,
    transferring: Option<SessionRef>,
    versions: &SaveVersions,
) {
    let Some(online) = online else {
        if let Some(session) = transferring {
            cx.env()
                .sessions
                .kick_session(&session, CloseReason::TransferFailed);
        }
        return;
    };

    if let (LeaveReason::Transfer(target), Some(session)) = (reason, transferring) {
        let sessions = cx.env().sessions.clone();
        let login = cx.env().login.clone();
        login.begin_transfer(uid, PendingTransfer { session, target }, sessions);
    }

    let held = owner_blocks(cx, uid, versions);
    enter_save_wait(cx.env(), uid, &online, held);
}

/// The `Leaving` hooks ran but nothing was taken out: re-entered, or held again with no client.
fn reenter(
    cx: &mut WorldCx<'_>,
    uid: Uid,
    player: Entity,
    reason: LeaveReason,
    source: &PersistError,
) {
    error!("player {} could not leave and stays: {source}", uid.0);
    let world_scene = open_shen_world_scene::PLUGIN.name;
    let in_scene = cx.registry.plugins().contains(&world_scene);
    // world-scene's `Leaving` hook freed the peer, and its `Spawned` hook will not run again.
    if in_scene && let Err(error) = assign_peer(cx.world, player) {
        error!("player {} got no peer back: {error}", uid.0);
        return;
    }

    if matches!(
        reason,
        LeaveReason::GraceExpired | LeaveReason::Disconnect(_)
    ) {
        cx.world.entity_mut(player).insert(HeldAgain);
        return detach_and_hold(cx, uid);
    }

    if !in_scene {
        return;
    }

    let relogin = LoginEnter { kind: LoginEnterKind::Relogin };
    if let Err(retcode) = begin_login_enter(cx.world, player, relogin) {
        error!(
            "player {} could not enter its scene again: {retcode:?}",
            uid.0
        );
    }
}

/// Until its newest unacknowledged saves land, no other game may load the player, else `Offline`.
pub(crate) fn enter_save_wait(
    env: &RuntimeEnv,
    uid: Uid,
    online: &OnlineEntry,
    held: Option<BTreeMap<BlockId, WaitingBlock>>,
) {
    let waiting = env.saves.with_latest(uid, |jobs| {
        let entry = wait_entry(online, &jobs, held)?;
        env.login.waits.insert(uid, entry);
        Some(())
    });
    match waiting {
        Some(()) => publish_status(env, node_status(uid, PlayerPresence::SAVE_WAIT, online)),
        None => went_offline(env, uid, online.epoch),
    }
}

/// `None` with no save of the player or its blocks waiting.
fn wait_entry(
    online: &OnlineEntry,
    jobs: &[&SaveJob],
    held: Option<BTreeMap<BlockId, WaitingBlock>>,
) -> Option<SaveWaitEntry> {
    let coverage = match held {
        Some(_) => BlockCoverage::Every,
        None => BlockCoverage::Unacked,
    };

    let mut player = None;
    let mut blocks = held.unwrap_or_default();
    for job in jobs {
        match (job.key, &job.body) {
            (AggregateKey::Player(_), SaveBody::Player { envelope, .. }) => {
                player = Some((job.version, envelope.clone()));
            }
            (AggregateKey::Block(_, block), SaveBody::Block(groups)) => {
                let waiting = WaitingBlock {
                    version: job.version,
                    groups: groups.clone(),
                    acked: false,
                };
                blocks.insert(block, waiting);
            }
            _ => {}
        }
    }

    let saving = blocks.values().any(|waiting| !waiting.acked);
    if player.is_none() && !saving {
        return None;
    }

    let (version, envelope) = match player {
        Some((version, envelope)) => (version, Some(envelope)),
        None => (DataVersion(0), None),
    };

    Some(SaveWaitEntry {
        epoch: online.epoch,
        version,
        player_acked: envelope.is_none(),
        envelope,
        account: online.account,
        created_at: online.created_at,
        blocks,
        coverage,
    })
}

/// Every block the owner's big world holds, at its version, or `None` in any other world.
fn owner_blocks(
    cx: &WorldCx<'_>,
    uid: Uid,
    versions: &SaveVersions,
) -> Option<BTreeMap<BlockId, WaitingBlock>> {
    let big = WorldKey { kind: WorldKind::Big, owner: uid };
    if cx.key() != big {
        return None;
    }

    let store = cx.world.get_resource::<BlockStore>()?;

    let mut held = BTreeMap::new();
    for (block, groups) in store.blocks() {
        let waiting = WaitingBlock {
            version: versions.blocks.get(&block).copied().unwrap_or_default(),
            groups: Arc::new(groups.clone()),
            acked: true,
        };
        held.insert(block, waiting);
    }

    Some(held)
}

/// The owner's dirty blocks at their versions plus one, or false when none went out.
fn submit_dirty_blocks(cx: &mut WorldCx<'_>, uid: Uid, versions: &mut SaveVersions) -> bool {
    if cx.key().owner != uid || !cx.world.contains_resource::<BlockStore>() {
        return false;
    }

    let dirty = match collect_dirty_blocks(cx.world) {
        Ok(dirty) => dirty,
        Err(error) => {
            error!(
                "blocks of {} not saved, kept for the next save: {error}",
                uid.0
            );
            return false;
        }
    };

    let submitted = !dirty.is_empty();

    for DirtyBlock { block, groups } in dirty {
        let version = versions.blocks.entry(block).or_default();
        version.0 += 1;
        cx.env().saves.submit(SaveJob {
            key: AggregateKey::Block(uid, block),
            version: *version,
            body: SaveBody::Block(Arc::new(groups)),
            after_ack: AfterAck::Nothing,
        });
    }

    submitted
}

/// The owner's dirty blocks alone, for a cadence check that finds the player clean.
pub(crate) fn save_blocks(cx: &mut WorldCx<'_>, uid: Uid) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    let mut versions = cx
        .world
        .get::<SaveVersions>(player)
        .cloned()
        .unwrap_or_default();
    if !submit_dirty_blocks(cx, uid, &mut versions) {
        return;
    }

    let now = cx.world.resource::<WallClock>().now();
    cx.world
        .entity_mut(player)
        .insert((versions, LastSave(now)));
}

/// A live persistent dungeon into the owner's entry first.
pub(crate) fn before_save(cx: &mut WorldCx<'_>, player: Entity) {
    if cx
        .registry
        .plugins()
        .contains(&open_shen_world_dungeon::PLUGIN.name)
    {
        open_shen_world_dungeon::instance::persistent::snapshot_live(cx.world, player);
    }
}

/// Saves now, whatever the cadence says, and sends nothing for a player without a restore.
pub fn save_now(cx: &mut WorldCx<'_>, uid: Uid) {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(uid) else {
        return;
    };

    before_save(cx, player);
    let outcome = match cx.registry.snapshot_player(cx.world, player) {
        Ok(outcome) => outcome,
        Err(error) => {
            error!("player {} could not be saved: {error}", uid.0);
            return;
        }
    };

    let now = cx.world.resource::<WallClock>().now();
    let after_ack = offline::after_ack(cx.world, player);
    let mut versions = cx
        .world
        .get::<SaveVersions>(player)
        .cloned()
        .unwrap_or_default();
    versions.player.0 += 1;
    let job = SaveJob {
        key: AggregateKey::Player(uid),
        version: versions.player,
        body: SaveBody::Player {
            envelope: Arc::new(outcome.envelope),
            summary: row_summary(cx.world, player),
        },
        after_ack,
    };

    submit_dirty_blocks(cx, uid, &mut versions);
    cx.world
        .entity_mut(player)
        .insert((versions, LastSave(now)));
    submit_player(cx, uid, job);
}

/// Every player save goes through here, so plugins hear of the logout's one too.
fn submit_player(cx: &WorldCx<'_>, uid: Uid, job: SaveJob) {
    cx.env().saves.submit(job);
    #[cfg(not(feature = "plugins"))]
    let _ = uid;
    #[cfg(feature = "plugins")]
    if let Some(plugins) = &cx.env().plugins {
        plugins.player_saved(uid);
    }
}

/// Saves the finished res collections beside the player for dbgate's token reply.
fn row_summary(world: &World, player: Entity) -> ProfileSummary {
    ProfileSummary {
        finished_res_collections: open_shen_player_quest::api::finished_res_collections(
            world, player,
        ),
        ..basic::summary(world, player)
    }
}

/// The reconnect hold: saved at once, kept in the world until the grace runs out.
fn hold(cx: &mut WorldCx<'_>, uid: Uid, player: Entity) {
    cx.world.entity_mut(player).remove::<HeldAgain>();
    save_now(cx, uid);
    if cx.registry.plugins().contains(&crate::seam::PLUGIN.name) {
        crate::seam::destroy_created(cx.world, player);
    }

    detach_and_hold(cx, uid);
    debug!("player {} disconnected, held for reconnect", uid.0);
}

/// Left again once the grace runs out.
///
/// With no grace, present until a relogin or the world stops.
fn detach_and_hold(cx: &mut WorldCx<'_>, uid: Uid) {
    cx.detach(uid);
    mp::on_detach(cx.world, uid);

    let login = cx.env().login.clone();
    login.locator.set_session(uid, None);
    if login.config.reconnect_grace().is_zero() {
        return;
    }

    if let Some(world) = login.locator.world_of(uid) {
        login.hold(uid, world);
    }
}

/// A transfer keeps its session, routed nowhere until the target's login takes it.
fn close_session(cx: &mut WorldCx<'_>, uid: Uid, reason: LeaveReason) -> Option<SessionRef> {
    let session = cx.detach(uid)?;
    let close = match reason {
        LeaveReason::Kick(close) => close,
        LeaveReason::Shutdown => CloseReason::ServerShutdown,
        LeaveReason::Logout => CloseReason::ClientClose,
        LeaveReason::ForeignWrite => CloseReason::ServerKick,
        LeaveReason::Disconnect(_) | LeaveReason::GraceExpired => return None,
        LeaveReason::Transfer(_) => {
            let route = Route::Transferring { uid };
            return cx
                .env()
                .sessions
                .set_route(&session, route)
                .then_some(session);
        }
    };

    cx.env().sessions.kick_session(&session, close);

    None
}

fn own_big_world(uid: Uid) -> WorldKey {
    WorldKey { kind: WorldKind::Big, owner: uid }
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

/// `PlayerLogoutReq` gets no response.
pub(crate) fn on_logout(world: &mut World, ctx: &HandlerCtx, _: PlayerLogoutReq) {
    let uid = ctx.uid;
    defer(world, move |cx| leave_world(cx, uid, LeaveReason::Logout));
}

/// Answered, then left as a `CLIENT_REQ` logout.
pub(crate) fn on_force_exit(
    world: &mut World,
    ctx: &HandlerCtx,
    _: PlayerForceExitReq,
) -> PlayerForceExitRsp {
    let uid = ctx.uid;
    defer(world, move |cx| force_exit(cx, uid));

    PlayerForceExitRsp::default()
}

/// Disconnects before the logout, so the candidate team hears a disconnect.
fn force_exit(cx: &mut WorldCx<'_>, uid: Uid) {
    on_disconnect(cx, uid);
    leave_world(cx, uid, LeaveReason::Logout);
}

/// Runs the disconnect hooks this server has.
fn on_disconnect(cx: &mut WorldCx<'_>, uid: Uid) {
    let dungeon = open_shen_world_dungeon::PLUGIN.name;
    if cx.registry.plugins().contains(&dungeon) {
        open_shen_world_dungeon::enter::candidate::on_disconnect(cx.world, uid);
    }

    let combat = open_shen_world_combat::PLUGIN.name;
    if cx.registry.plugins().contains(&combat) {
        open_shen_world_combat::vitals::stamina::on_disconnect(cx.world, uid);
    }

    #[cfg(feature = "world-play")]
    if cx
        .registry
        .plugins()
        .contains(&open_shen_world_play::PLUGIN.name)
    {
        open_shen_world_play::multistage::hide_and_seek::on_disconnect(cx.world, uid);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_ecs::prelude::{
        PartError, PersistEntry, PersistScope, PlayerPhase, Registrar, Registry, SchemaVersion,
        changed_on_root,
    };
    use open_shen_player_core::basic::profile::Profile;
    use open_shen_player_core::basic::props::{PlayerProp, PlayerProps, set_prop};
    use open_shen_proto::game::DungeonCandidateTeamDismissReason;
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_transport::proto::{
        CommitOutcome, LoginCommitRsp, SavePlayerReq, SavePlayerRsp, SaveResult,
    };
    use open_shen_transport::tunnel::OutboundBatch;
    use open_shen_transport::{FailStatus, Request};
    use open_shen_types::{AccountId, DungeonId, Retcode, UnixMillis};
    use open_shen_world_dungeon::CandidateTeam;
    use open_shen_world_dungeon::enter::candidate::{CandidateMember, MemberState};
    use tokio::time::Instant;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::LoginEpoch;
    use crate::login::born::tests as born;
    use crate::runtime::testing::{
        Harness, LEVEL, fixture_pack, login_registry, scene_three_preset, until, within,
    };

    const UID: u32 = 10001;

    async fn harness(reconnect_grace_ms: u64) -> Harness {
        let config = LoginSaveConfig { reconnect_grace_ms, ..LoginSaveConfig::default() };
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
    async fn every_player_save_carries_the_nickname_and_level_for_the_row() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        let world = harness.world(UID);
        world
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let profile = Profile {
                    nickname: "second2".to_owned(),
                    ..Profile::default()
                };

                cx.world
                    .entity_mut(player)
                    .insert((profile, PlayerProps::default()));
                set_prop(cx.world, player, PlayerProp::PlayerLevel, 7);
                save_now(cx, Uid(UID));
            })
            .await
            .unwrap();

        let periodic = harness.dbgate.next_save().await;
        assert_eq!(
            (periodic.message.nickname.as_str(), periodic.message.level),
            ("second2", 7)
        );
        written(periodic).await;

        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 2);
        let leaving = harness.dbgate.next_save().await;
        assert_eq!(
            (leaving.message.nickname.as_str(), leaving.message.level),
            ("second2", 7)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_force_exit_is_answered_then_logs_out_with_client_close() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        harness
            .gate
            .send_packet(7, PlayerForceExitReq::default().into(), 2);

        let (_, rsp, _) = harness
            .gate
            .kinds_until(7, MessageKind::PlayerForceExitRsp)
            .await;
        assert_eq!(PlayerForceExitRsp::try_from(rsp).unwrap().retcode, 0);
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
        harness.env.shutdown.cancel();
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
            body: SaveBody::Player {
                envelope: Arc::default(),
                summary: ProfileSummary::default(),
            },
            after_ack: AfterAck::Nothing,
        });

        let in_flight = harness.dbgate.next_save().await;
        let waiting = SaveWaitEntry {
            epoch: LoginEpoch::new(3).unwrap(),
            version: DataVersion(4),
            envelope: Some(Arc::default()),
            account: AccountId(UID),
            created_at: UnixMillis(42),
            blocks: Default::default(),
            coverage: crate::save::wait::BlockCoverage::Every,
            player_acked: false,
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

    /// Every `Leaving` hook run makes the snapshot after it fail.
    fn always_aborts(world: &mut World, player: Entity) {
        world.entity_mut(player).insert(Unsavable);
    }

    /// The first `Leaving` hook run makes the snapshot fail, the retry's lets it pass.
    fn aborts_once(world: &mut World, player: Entity) {
        let mut entity = world.entity_mut(player);
        if entity.take::<Unsavable>().is_none() {
            entity.insert(Unsavable);
        }
    }

    fn aborting(leaving: fn(&mut World, Entity)) -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.persist(UNSAVABLE);
        registrar.on_player(PlayerPhase::Leaving, leaving);

        registrar.finish().unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn an_aborted_leave_saves_nothing_and_keeps_the_player_online() {
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(aborting(always_aborts), config).await;
        harness.log_in_new(7, UID).await;
        let leave = |cx: &mut WorldCx<'_>| {
            leave_world(cx, Uid(UID), LeaveReason::Logout);
            let present = cx.world.resource::<PlayerIndex>().get(Uid(UID)).is_some();

            (present, cx.is_attached(Uid(UID)))
        };

        let stayed = harness.world(UID).run(leave).await.unwrap();
        assert_eq!(stayed, (true, true));
        assert!(harness.env.login.locator.get(Uid(UID)).is_some());
        assert!(harness.env.login.waits.is_empty());
        assert_eq!(harness.env.saves.pending(), 0);
        let closed = tokio::time::timeout(Duration::from_secs(1), harness.gate.closed(7));
        assert!(closed.await.is_err(), "the session stays open");
    }

    #[tokio::test(start_paused = true)]
    async fn an_aborted_leave_keeps_the_session_and_reenters_the_scene() {
        let mut registrar = Registrar::new();
        registrar.add(open_shen_world_scene::PLUGIN);
        registrar.add(open_shen_player_core::PLUGIN);
        registrar.add(crate::login::plugin());
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(UNSAVABLE);
        registrar.on_player(PlayerPhase::Leaving, always_aborts);
        // The seam's login burst reads these; world-combat, which inserts them, is left out.
        registrar.init_world(|world, _| {
            world.init_resource::<open_shen_world_combat::SatiationParams>();
        });

        let registry = registrar.finish().unwrap();
        let config = LoginSaveConfig::default();
        let preset = scene_three_preset("");
        let mut harness = Harness::with_world(registry, config, fixture_pack(), preset).await;
        born::born_in(&mut harness).await;
        written(harness.dbgate.next_save().await).await;
        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 3);
        let last = MessageKind::PlayerEnterSceneNotify;
        harness.gate.packets_until(7, last).await;
        let entered = |cx: &mut WorldCx<'_>| {
            let peer = open_shen_world_scene::peer::peer_of(cx.world, Uid(UID));
            (cx.is_attached(Uid(UID)), peer.is_some())
        };

        assert_eq!(harness.world(UID).run(entered).await.unwrap(), (true, true));
        assert!(harness.env.login.waits.is_empty());
    }

    /// The leave flushes the dismiss straight to the leaver's session.
    async fn dismiss_reason(harness: &mut Harness) -> DungeonCandidateTeamDismissReason {
        let last = MessageKind::DungeonCandidateTeamDismissNotify;
        let (_, packet, _) = harness.gate.kinds_until(7, last).await;
        let Packet::DungeonCandidateTeamDismissNotify(notify) = packet else {
            unreachable!()
        };

        notify.reason
    }

    #[tokio::test(start_paused = true)]
    async fn a_disconnect_with_no_grace_leaves_the_candidate_team_as_a_disconnect() {
        let built = crate::GameBuilder::stock().assemble().unwrap();
        let config = LoginSaveConfig {
            reconnect_grace_ms: 0,
            ..LoginSaveConfig::default()
        };

        let preset = scene_three_preset("");
        let mut harness = Harness::start(
            built.registry,
            config,
            fixture_pack(),
            preset,
            built.offline_ops,
        )
        .await;
        harness.log_in_new(7, UID).await;

        let disconnect = |cx: &mut WorldCx<'_>| {
            let leader = CandidateMember {
                uid: Uid(UID),
                avatars: Vec::new(),
                state: MemberState::Ready,
            };

            let team = CandidateTeam {
                dungeon_id: Some(DungeonId(1)),
                members: vec![leader],
                ..CandidateTeam::default()
            };

            cx.world.insert_resource(team);
            let reason = LeaveReason::Disconnect(CloseReason::ClientClose);
            leave_world(cx, Uid(UID), reason);
        };

        harness.world(UID).run(disconnect).await.unwrap();

        assert_eq!(
            dismiss_reason(&mut harness).await,
            DungeonCandidateTeamDismissReason::TPDR_DISCONNECT
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_force_exit_leaves_the_candidate_team_as_a_disconnect() {
        let built = crate::GameBuilder::stock().assemble().unwrap();
        let preset = scene_three_preset("");
        let mut harness = Harness::start(
            built.registry,
            LoginSaveConfig::default(),
            fixture_pack(),
            preset,
            built.offline_ops,
        )
        .await;
        harness.log_in_new(7, UID).await;

        let exit = |cx: &mut WorldCx<'_>| {
            let leader = CandidateMember {
                uid: Uid(UID),
                avatars: Vec::new(),
                state: MemberState::Ready,
            };

            let team = CandidateTeam {
                dungeon_id: Some(DungeonId(1)),
                members: vec![leader],
                ..CandidateTeam::default()
            };

            cx.world.insert_resource(team);
            force_exit(cx, Uid(UID));
        };

        harness.world(UID).run(exit).await.unwrap();

        assert_eq!(
            dismiss_reason(&mut harness).await,
            DungeonCandidateTeamDismissReason::TPDR_DISCONNECT
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_player_whose_leave_aborts_is_held_for_another_grace() {
        let config = LoginSaveConfig {
            reconnect_grace_ms: 2_000,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(aborting(aborts_once), config).await;
        harness.log_in_new(7, UID).await;
        let from = Instant::now();
        close(&harness, 7);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        assert!(
            from.elapsed() >= Duration::from_secs(4),
            "{:?}",
            from.elapsed()
        );
        assert_eq!(written(harness.dbgate.next_save().await).await, 2);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_player_whose_leave_aborts_twice_goes_unsaved_and_is_reported_lost() {
        let config = LoginSaveConfig {
            reconnect_grace_ms: 2_000,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(aborting(always_aborts), config).await;
        harness.log_in_new(7, UID).await;
        let world = harness.world(UID);
        let from = Instant::now();
        close(&harness, 7);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        let two_graces = Duration::from_secs(4)..Duration::from_secs(6);
        assert!(two_graces.contains(&from.elapsed()), "{:?}", from.elapsed());
        assert!(harness.env.login.locator.is_empty());
        let gone = world
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(UID)).is_none())
            .await
            .unwrap();
        assert!(gone);
        let left = harness.env.saves.drained(Instant::now()).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(Uid(UID))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_relogin_and_fresh_hold_give_a_held_again_player_another_hold() {
        let config = LoginSaveConfig {
            reconnect_grace_ms: 2_000,
            ..LoginSaveConfig::default()
        };

        let mut harness = Harness::new(aborting(always_aborts), config).await;
        harness.log_in_new(7, UID).await;
        close(&harness, 7);
        written(harness.dbgate.next_save().await).await;
        // The first grace expiry aborts at 2 s and holds it again; rebound before the next.
        tokio::time::sleep(Duration::from_secs(3)).await;
        harness.start_login(8, UID);
        harness.node.commit().await;
        harness.gate.login_rsp(8).await;
        let from = Instant::now();
        close(&harness, 8);
        while harness.node.next_status().await.presence != PlayerPresence::OFFLINE {}
        let two_graces = Duration::from_secs(4)..Duration::from_secs(6);
        assert!(two_graces.contains(&from.elapsed()), "{:?}", from.elapsed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_disconnect_after_login_stops_arms_no_hold_and_the_world_stop_saves_it() {
        let mut harness = harness(2_000).await;
        harness.log_in_new(7, UID).await;
        // The harness's tunnel reader is a login task, so this stop never returns.
        let login = harness.env.login.clone();
        tokio::spawn(async move { login.stop().await });
        tokio::task::yield_now().await;
        close(&harness, 7);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        tokio::time::sleep(Duration::from_secs(3)).await;
        let present = harness
            .world(UID)
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(UID)).is_some())
            .await
            .unwrap();
        assert!(present);
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        assert_eq!(written(harness.dbgate.next_save().await).await, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_kick_whose_leave_aborts_still_closes_with_its_reason() {
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(aborting(always_aborts), config).await;
        harness.log_in_new(7, UID).await;
        crate::login::node::kick(&harness.env, Uid(UID), CloseReason::ServerKillClient);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKillClient);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        assert!(harness.env.login.locator.get(Uid(UID)).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopping_world_retries_an_aborted_leave_once() {
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(aborting(aborts_once), config).await;
        harness.log_in_new(7, UID).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        assert_eq!(written(harness.dbgate.next_save().await).await, 1);
        within(shutdown::flush(&harness.env)).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopping_world_reports_a_twice_aborted_leave_lost_and_stops() {
        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(aborting(always_aborts), config).await;
        harness.log_in_new(7, UID).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        assert!(harness.env.login.locator.is_empty());
        assert!(harness.env.login.waits.is_empty());
        let left = within(shutdown::flush(&harness.env)).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(Uid(UID))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stopping_world_reports_any_player_it_leaves_unsaved_lost() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.on_player(PlayerPhase::Leaving, |world, player| {
            world.despawn(player);
        });

        let config = LoginSaveConfig::default();
        let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
        harness.log_in_new(7, UID).await;
        harness.env.shutdown.cancel();
        within(harness.env.directory.wait_all()).await;
        let left = within(shutdown::flush(&harness.env)).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(Uid(UID))]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_leave_save_keeps_the_save_wait_entry_for_a_relogin_here() {
        let mut harness = harness(120_000).await;
        harness.log_in_new(7, UID).await;
        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 2);
        let save_wait = harness.node.next_status().await;
        assert_eq!(save_wait.presence, PlayerPresence::SAVE_WAIT);
        let refused = harness.dbgate.next_save().await;
        refused
            .fail(FailStatus::BadRequest, "rejected")
            .await
            .unwrap();
        until(|| harness.env.saves.pending() == 0).await;
        assert!(harness.env.login.waits.get(Uid(UID)).is_some());
        let left = harness.env.saves.drained(Instant::now()).await.unwrap_err();
        assert_eq!(left, [AggregateKey::Player(Uid(UID))]);
        harness.start_login(8, UID);
        harness.node.commit().await;
        let (rsp, _) = harness.gate.login_rsp(8).await;
        assert_eq!((rsp.is_new_player, rsp.player_data_version), (false, 1));
        let load = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_load());
        assert!(load.await.is_err(), "resumed from memory");
    }

    mod blocks {
        use open_shen_ecs::prelude::{Intent, SaveEnvelope, SchemaVersion, StoredBlob, request};
        use open_shen_transport::proto::{BlockSaveResult, SaveBlocksReq, SaveBlocksRsp};
        use open_shen_types::GroupId;
        use open_shen_world_group::persist::{insert_loaded_blocks, mark_block_dirty};

        use super::*;
        use crate::runtime::WorldHandle;
        use crate::save::envelope::{BlockGroups, open_block};

        const BLOCK: BlockId = BlockId(4);

        /// One group whose state part stands for a picked gather point and an opened chest.
        fn picked() -> BlockGroups {
            let mut group = SaveEnvelope::default();
            let part = StoredBlob {
                schema: SchemaVersion(1),
                data: Arc::from(&b"gathered 1, opened 2"[..]),
            };
            group
                .components
                .insert("world-group/group".to_owned(), part);

            BlockGroups::from([(GroupId(7), group)])
        }

        async fn dirty(world: &WorldHandle) {
            let changed = |cx: &mut WorldCx<'_>| {
                insert_loaded_blocks(cx.world, vec![(BLOCK, picked())]);
                mark_block_dirty(cx.world, BLOCK);
            };
            world.run(changed).await.unwrap();
        }

        async fn held(world: &WorldHandle) -> (Option<SaveEnvelope>, SaveVersions) {
            let read = |cx: &mut WorldCx<'_>| {
                let store = cx.world.resource::<BlockStore>();
                let group = store.group(BLOCK, GroupId(7)).cloned();
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let versions = cx.world.get::<SaveVersions>(player).cloned().unwrap();

                (group, versions)
            };

            world.run(read).await.unwrap()
        }

        async fn logged_in() -> (Harness, WorldHandle) {
            let mut harness = born::stock_harness("").await;
            harness.log_in_new(7, UID).await;
            let world = harness.world(UID);

            (harness, world)
        }

        async fn log_out(world: &WorldHandle) {
            let logout = |cx: &mut WorldCx<'_>| leave_world(cx, Uid(UID), LeaveReason::Logout);
            world.run(logout).await.unwrap();
        }

        async fn block_written(request: Request<SaveBlocksReq, SaveBlocksRsp>) -> u32 {
            let [saved] = request.message.blocks.as_slice() else {
                panic!("one block per save");
            };

            let version = saved.data_version;
            let reply = SaveBlocksRsp {
                retcode: Retcode::SUCC.0,
                results: vec![BlockSaveResult {
                    block_id: saved.block_id,
                    result: SaveResult::WRITTEN,
                    stored_data_version: version,
                    ..BlockSaveResult::default()
                }],
                ..SaveBlocksRsp::default()
            };

            request.reply(&reply).await.unwrap();

            version
        }

        #[tokio::test(start_paused = true)]
        async fn a_logout_waits_for_the_owners_block_save_before_going_offline() {
            let (mut harness, world) = logged_in().await;
            dirty(&world).await;
            harness.dbgate.hold_block_saves();
            log_out(&world).await;
            written(harness.dbgate.next_save().await).await;
            let request = harness.dbgate.next_block_save().await;
            let [saved] = request.message.blocks.as_slice() else {
                panic!("one block per save");
            };

            assert_eq!((saved.block_id, saved.data_version), (BLOCK.0, 1));
            let blob = open_shen_data::SealedBlob::from_stored(saved.blob.clone());
            assert_eq!(open_block(Uid(UID), &blob).unwrap(), picked());
            let waits = &harness.env.login.waits;
            until(|| waits.get(Uid(UID)).is_some_and(|entry| entry.player_acked)).await;
            let reply = SaveBlocksRsp {
                retcode: Retcode::SUCC.0,
                results: vec![BlockSaveResult {
                    block_id: BLOCK.0,
                    result: SaveResult::WRITTEN,
                    stored_data_version: 1,
                    ..BlockSaveResult::default()
                }],
                ..SaveBlocksRsp::default()
            };

            request.reply(&reply).await.unwrap();
            until(|| harness.env.login.waits.get(Uid(UID)).is_none()).await;
        }

        /// What daily tasks' `Leaving` hook queues: an intent that changes a block.
        #[derive(Debug)]
        struct ChangeBlock;

        impl Intent for ChangeBlock {}

        #[tokio::test(start_paused = true)]
        async fn a_logout_saves_the_blocks_its_leaving_hooks_queued_changes_to() {
            let mut registrar = Registrar::new();
            registrar.add(crate::login::plugin());
            registrar.persist(LEVEL);
            registrar.on_player(PlayerPhase::Leaving, |world, _| request(world, ChangeBlock));
            registrar.on_intent(|world, ChangeBlock| mark_block_dirty(world, BLOCK));
            let config = LoginSaveConfig::default();
            let mut harness = Harness::new(registrar.finish().unwrap(), config).await;
            harness.log_in_new(7, UID).await;
            let world = harness.world(UID);
            let loaded = |cx: &mut WorldCx<'_>| {
                cx.world.init_resource::<BlockStore>();
                insert_loaded_blocks(cx.world, vec![(BLOCK, picked())]);
            };

            world.run(loaded).await.unwrap();
            harness.dbgate.hold_block_saves();

            log_out(&world).await;
            written(harness.dbgate.next_save().await).await;

            let request = harness.dbgate.next_block_save().await;
            assert_eq!(block_written(request).await, 1);
        }

        #[tokio::test(start_paused = true)]
        async fn a_saved_block_comes_back_after_a_restart_and_a_login() {
            let (mut harness, world) = logged_in().await;
            dirty(&world).await;
            log_out(&world).await;
            let (blob, version) = born::saved_offline(&mut harness).await;
            let rows = harness.dbgate.block_rows();
            harness.shutdown().await;

            let mut restarted = born::stock_harness("").await;
            for row in rows {
                restarted.dbgate.put_block(row);
            }

            restarted.start_login(8, UID);
            restarted.node.commit().await;
            restarted.answer_load(Some(blob), version).await;
            restarted.gate.login_rsp(8).await;
            let (group, versions) = held(&restarted.world(UID)).await;
            assert_eq!(group.as_ref(), picked().get(&GroupId(7)));
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(1))]));
        }

        #[tokio::test(start_paused = true)]
        async fn a_login_from_dbgate_takes_its_rows_over_a_world_still_running() {
            let (mut harness, world) = logged_in().await;
            dirty(&world).await;
            log_out(&world).await;
            let (blob, version) = born::saved_offline(&mut harness).await;
            let foreign = BlockGroups::from([(GroupId(7), SaveEnvelope::default())]);
            let row = open_shen_transport::proto::BlockData {
                block_id: BLOCK.0,
                data_version: 5,
                blob: envelope::seal_block(&foreign).unwrap().as_bytes().to_vec(),
                ..open_shen_transport::proto::BlockData::default()
            };

            harness.dbgate.put_block(row);
            harness.start_login(8, UID);
            harness.node.commit().await;
            harness.answer_load(Some(blob), version).await;
            harness.gate.login_rsp(8).await;
            let (group, versions) = held(&harness.world(UID)).await;
            assert_eq!(group, Some(SaveEnvelope::default()));
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(5))]));
        }

        #[tokio::test(start_paused = true)]
        async fn a_new_player_saves_above_block_rows_left_without_a_player_row() {
            let mut harness = born::stock_harness("").await;
            let row = open_shen_transport::proto::BlockData {
                block_id: BLOCK.0,
                data_version: 3,
                blob: envelope::seal_block(&picked()).unwrap().as_bytes().to_vec(),
                ..open_shen_transport::proto::BlockData::default()
            };

            harness.dbgate.put_block(row);
            harness.log_in_new(7, UID).await;
            let world = harness.world(UID);
            let (group, versions) = held(&world).await;
            assert_eq!(group, None);
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(3))]));
            dirty(&world).await;
            log_out(&world).await;
            born::saved_offline(&mut harness).await;
            assert_eq!(saved_versions(&harness), [(BLOCK.0, 4)]);
        }

        #[tokio::test(start_paused = true)]
        async fn a_new_players_untouched_block_row_stays_empty_at_the_next_login() {
            let mut harness = born::stock_harness("").await;
            let row = open_shen_transport::proto::BlockData {
                block_id: BLOCK.0,
                data_version: 3,
                blob: envelope::seal_block(&picked()).unwrap().as_bytes().to_vec(),
                ..open_shen_transport::proto::BlockData::default()
            };

            harness.dbgate.put_block(row);
            harness.log_in_new(7, UID).await;
            log_out(&harness.world(UID)).await;
            let (blob, version) = born::saved_offline(&mut harness).await;
            assert_eq!(saved_versions(&harness), [(BLOCK.0, 4)]);
            harness.start_login(8, UID);
            harness.node.commit().await;
            harness.answer_load(Some(blob), version).await;
            harness.gate.login_rsp(8).await;
            let (group, versions) = held(&harness.world(UID)).await;
            assert_eq!(group, None);
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(4))]));
        }

        #[tokio::test(start_paused = true)]
        async fn a_leave_from_the_owners_home_holds_no_block_snapshot() {
            let harness = born::stock_harness("").await;
            let home = WorldKey { kind: WorldKind::Home, owner: Uid(UID) };
            let world = harness.env.directory.get_or_start(home, &harness.env);
            let held = |cx: &mut WorldCx<'_>| {
                let store = cx.world.contains_resource::<BlockStore>();
                let held = owner_blocks(cx, Uid(UID), &SaveVersions::default());

                (store, held.is_some())
            };

            assert_eq!(world.run(held).await.unwrap(), (true, false));
        }

        fn saved_versions(harness: &Harness) -> Vec<(u32, u32)> {
            let rows = harness.dbgate.block_rows();
            rows.iter()
                .map(|row| (row.block_id, row.data_version))
                .collect()
        }

        #[tokio::test(start_paused = true)]
        async fn each_save_now_sends_a_dirty_block_one_version_above_the_last() {
            let (mut harness, world) = logged_in().await;
            harness.dbgate.hold_block_saves();
            dirty(&world).await;
            world.run(|cx| save_now(cx, Uid(UID))).await.unwrap();
            written(harness.dbgate.next_save().await).await;
            assert_eq!(
                block_written(harness.dbgate.next_block_save().await).await,
                1
            );
            let redirty = |cx: &mut WorldCx<'_>| mark_block_dirty(cx.world, BLOCK);
            world.run(redirty).await.unwrap();
            world.run(|cx| save_now(cx, Uid(UID))).await.unwrap();
            written(harness.dbgate.next_save().await).await;
            assert_eq!(
                block_written(harness.dbgate.next_block_save().await).await,
                2
            );
            let (_, versions) = held(&world).await;
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(2))]));
        }

        #[tokio::test(start_paused = true)]
        async fn the_cadence_saves_a_dirty_block_of_a_clean_player() {
            let built = crate::GameBuilder::stock().assemble().unwrap();
            let config = LoginSaveConfig {
                save_interval_ms: 10_000,
                ..LoginSaveConfig::default()
            };

            let preset = scene_three_preset("");
            let mut harness = Harness::start(
                built.registry,
                config,
                fixture_pack(),
                preset,
                built.offline_ops,
            )
            .await;
            harness.log_in_new(7, UID).await;
            let world = harness.world(UID);
            world.run(|cx| save_now(cx, Uid(UID))).await.unwrap();
            written(harness.dbgate.next_save().await).await;
            harness.dbgate.hold_block_saves();
            dirty(&world).await;
            tokio::time::sleep(Duration::from_secs(11)).await;
            assert_eq!(
                block_written(harness.dbgate.next_block_save().await).await,
                1
            );
            let save = tokio::time::timeout(Duration::from_secs(1), harness.dbgate.next_save());
            assert!(save.await.is_err(), "the player was clean");
        }

        #[tokio::test(start_paused = true)]
        async fn a_shutdown_saves_the_owners_dirty_blocks() {
            let (mut harness, world) = logged_in().await;
            dirty(&world).await;
            harness.env.shutdown.cancel();
            within(harness.env.directory.wait_all()).await;
            born::saved_offline(&mut harness).await;
            within(shutdown::flush(&harness.env)).await.unwrap();
            assert_eq!(saved_versions(&harness), [(BLOCK.0, 1)]);
        }

        #[tokio::test(start_paused = true)]
        async fn a_save_wait_relogin_after_the_world_stopped_asks_dbgate_for_no_block() {
            let (mut harness, world) = logged_in().await;
            dirty(&world).await;
            harness.dbgate.hold_block_saves();
            log_out(&world).await;
            written(harness.dbgate.next_save().await).await;
            let _unanswered = harness.dbgate.next_block_save().await;
            world.finished().await;
            harness.start_login(8, UID);
            harness.node.commit().await;
            harness.gate.login_rsp(8).await;
            let (group, versions) = held(&harness.world(UID)).await;
            assert_eq!(group.as_ref(), picked().get(&GroupId(7)));
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(1))]));
            assert_eq!(harness.dbgate.block_loads(), 0);
        }

        #[tokio::test(start_paused = true)]
        async fn a_save_wait_entry_without_a_player_save_loads_the_player_from_dbgate() {
            let (mut harness, world) = logged_in().await;
            log_out(&world).await;
            let (blob, version) = born::saved_offline(&mut harness).await;
            let waiting = wait::WaitingBlock {
                version: DataVersion(3),
                groups: Arc::new(picked()),
                acked: false,
            };

            let entry = SaveWaitEntry {
                epoch: LoginEpoch::new(3).unwrap(),
                version: DataVersion(0),
                envelope: None,
                account: AccountId(UID),
                created_at: UnixMillis(42),
                blocks: BTreeMap::from([(BLOCK, waiting)]),
                coverage: BlockCoverage::Unacked,
                player_acked: true,
            };

            harness.env.login.waits.insert(Uid(UID), entry);
            harness.start_login(8, UID);
            harness.node.commit().await;
            harness.answer_load(Some(blob), version).await;
            let (rsp, _) = harness.gate.login_rsp(8).await;
            assert_eq!(rsp.player_data_version, version);
            let (group, versions) = held(&harness.world(UID)).await;
            assert_eq!(group.as_ref(), picked().get(&GroupId(7)));
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(3))]));
            assert!(harness.env.login.waits.get(Uid(UID)).is_none());
        }

        #[tokio::test(start_paused = true)]
        async fn a_save_wait_relogin_takes_its_waiting_block_over_the_dbgate_row() {
            let mut harness = born::stock_harness("").await;
            let stale = BlockGroups::from([(GroupId(7), SaveEnvelope::default())]);
            let row = open_shen_transport::proto::BlockData {
                block_id: BLOCK.0,
                data_version: 2,
                blob: envelope::seal_block(&stale).unwrap().as_bytes().to_vec(),
                ..open_shen_transport::proto::BlockData::default()
            };

            harness.dbgate.put_block(row);
            let waiting = wait::WaitingBlock {
                version: DataVersion(3),
                groups: Arc::new(picked()),
                acked: false,
            };

            let entry = SaveWaitEntry {
                epoch: LoginEpoch::new(3).unwrap(),
                version: DataVersion(4),
                envelope: Some(Arc::default()),
                account: AccountId(UID),
                created_at: UnixMillis(42),
                blocks: BTreeMap::from([(BLOCK, waiting)]),
                coverage: BlockCoverage::Unacked,
                player_acked: false,
            };

            harness.env.login.waits.insert(Uid(UID), entry);
            harness.start_login(7, UID);
            harness.node.commit().await;
            harness.gate.login_rsp(7).await;
            let (group, versions) = held(&harness.world(UID)).await;
            assert_eq!(group.as_ref(), picked().get(&GroupId(7)));
            assert_eq!(versions.blocks, BTreeMap::from([(BLOCK, DataVersion(3))]));
        }
    }
}
