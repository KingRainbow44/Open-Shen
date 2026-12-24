//! Entering the world, on the world task: restore, the silent stage, the burst, the response.

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use open_shen_data::{DataVersion, OfflineOpRow};
use open_shen_ecs::prelude::{
    Component, Entity, HandlerCtx, LastPing, Outbox, PlayerIndex, PlayerPhase, PlayerUid,
    ProtocolVersion, Recipient, Registry, SaveEnvelope, WallClock, World, WorldKind, WorldRole,
};
use open_shen_player_core::avatar;
use open_shen_player_core::basic::LoginPlatform;
use open_shen_player_core::basic::time::TickPivot;
use open_shen_proto::Packet;
use open_shen_proto::game::{
    DoSetPlayerBornDataNotify, JoinHomeWorldFailNotify, JoinPlayerFailNotify, LanguageType,
    PlayerLoginReq, PlayerLoginRsp,
};
use open_shen_transport::{HotfixConfig, OperatorKey};
use open_shen_types::{
    AccountId, BlockId, ClientSeq, CloseReason, PermissionSet, Retcode, Uid, UnixMillis,
};
use open_shen_world_group::persist::{BlockStore, insert_loaded_blocks, mark_block_dirty};
use open_shen_world_scene::enter::{
    Arrival, LoginEnter, LoginEnterKind, begin_arrival, begin_login_enter,
};
use tracing::{debug, warn};

use super::born::{AwaitingBornData, auto_born};
use super::driver::LoginError;
use super::hotfix::with_versions;
use super::language::{ClientLanguage, PlayerCreatedAt};
use super::ping::PingClock;
use super::segment_crc;
use super::{LoginEpoch, OnlineEntry, lock};
use crate::coop::{self, Target};
use crate::multi::mp;
use crate::runtime::{Laps, Route, SessionRef, WorldCx, WorldHandle, defer};
use crate::save::cadence::{self, LastSave};
use crate::save::envelope::BlockGroups;
use crate::save::offline;
use crate::save::{LeaveReason, SaveVersions, leave_world};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginKind {
    Fresh,
    Relogin,
    Transfer,
}

/// How a transfer login enters the world `coop::admit` picked for it.
#[derive(Clone)]
pub(crate) struct TransferEntry {
    pub target: Target,
    pub role: WorldRole,
    pub enter: TransferEnter,
}

#[derive(Clone)]
pub(crate) enum TransferEnter {
    Arrival(Arrival),
    /// Admission failed: the own world, entered as a login, after `JoinPlayerFailNotify`.
    Fallback(Retcode),
}

/// What world-scene is asked once the burst is out.
pub(crate) enum EnterCall {
    Login(LoginEnterKind),
    Arrival(Arrival),
}

/// Runtime only: how the player's current session logged in.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginInfo {
    pub kind: LoginKind,
    pub is_new: bool,
}

/// Runtime only: `PlayerLoginReq.client_token`, which tells a client relogin from a new client.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientToken(pub u32);

/// Runtime only: the account's permissions, a copy of the locator's for world handlers.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Grants(pub(crate) PermissionSet);

#[derive(Clone)]
pub(crate) struct LoginInput {
    pub uid: Uid,
    pub session: SessionRef,
    pub world: WorldHandle,
    pub epoch: LoginEpoch,
    pub account: AccountId,
    pub permissions: PermissionSet,
    pub created_at: UnixMillis,
    pub req_seq: ClientSeq,
    pub req: PlayerLoginReq,
    pub is_new: bool,
    pub envelope: Arc<SaveEnvelope>,
    pub versions: SaveVersions,
    /// The owner's block rows, for the block store before any group loads.
    pub blocks: Vec<(BlockId, BlockGroups)>,
    /// Of those, the ones emptied over a row dbgate still holds, dirty from the start.
    pub emptied: Vec<BlockId>,
    /// The save-wait entry it loaded from, by version, which goes once the player is in.
    pub from_wait: Option<DataVersion>,
    pub kick: Arc<Mutex<Option<CloseReason>>>,
    /// A permissions change since `account.get`, which replaces `permissions` on attach.
    pub granted: Arc<Mutex<Option<PermissionSet>>>,
    /// The attempt's, so the online entry keeps comparing account notifies against it.
    pub account_updated_at: Arc<AtomicU64>,
    /// The session's `[[dispatch.hotfix]]` entry, if its client version has one.
    pub hotfix: Option<HotfixConfig>,
    pub operator: Option<Arc<OperatorKey>>,
    pub protocol_version: ProtocolVersion,
    /// Queued past the saved cursor, applied before the login hooks and the burst.
    pub offline_ops: Vec<OfflineOpRow>,
    pub transfer: Option<TransferEntry>,
}

/// Everything restore and the login hooks push for this player is dropped: the burst says it all.
pub(crate) fn enter_world(cx: &mut WorldCx<'_>, mut input: LoginInput) -> Result<(), LoginError> {
    let mut laps = Laps::start();
    let mark = cx.world.resource::<Outbox>().len();
    let role = input
        .transfer
        .as_ref()
        .map_or(WorldRole::Owner, |transfer| transfer.role);

    let player = restore(cx, &mut input, role)?;
    laps.lap("restore");

    stamp_session(cx, &mut input, player);
    laps.lap("session and offline ops");

    cx.registry
        .run_player_hooks(cx.world, PlayerPhase::Login, player);
    laps.lap("login hooks");
    cx.world.resource_mut::<Outbox>().truncate(mark);

    let check_every = cx.env().login.config.check_interval();
    cadence::start(cx.world, player, check_every);

    // Step 1: Attach the session to the world.
    let online = online_entry(&input);
    // Before attach: a leave from here on puts its own entry in at this same version.
    if let Some(version) = input.from_wait {
        cx.env().login.waits.remove_version(input.uid, version);
    }

    // Before attach: a session closed meanwhile holds the guest, and its leave pairs with this.
    if role == WorldRole::Guest {
        match cx.key().kind {
            WorldKind::Big => coop::arrived(cx.world, input.uid),
            WorldKind::Home => coop::arrived_home(cx.world, input.uid),
        }
    }

    if !attach(cx, &input, player, online) {
        return Ok(());
    }

    offline::catch_up(cx, input.uid);
    laps.lap("attach");

    // Step 2: Enter the scene, or wait for the born screen, and answer.
    let call = match input.transfer.as_ref().map(|transfer| &transfer.enter) {
        Some(TransferEnter::Arrival(arrival)) => EnterCall::Arrival(arrival.clone()),
        Some(TransferEnter::Fallback(_)) | None => EnterCall::Login(LoginEnterKind::Fresh),
    };

    let retcode = enter_or_await_born(cx, &input, player, call);
    laps.lap("burst and entry");

    respond(cx, &input, player, login_response(&input, retcode));
    debug!("enter of {} took {:?}: {laps}", input.uid.0, laps.total());

    Ok(())
}

/// Only the owner's world carries the block rows, which go in before the restore reads them.
fn restore(
    cx: &mut WorldCx<'_>,
    input: &mut LoginInput,
    role: WorldRole,
) -> Result<Entity, LoginError> {
    if role == WorldRole::Owner && cx.world.contains_resource::<BlockStore>() {
        insert_loaded_blocks(cx.world, std::mem::take(&mut input.blocks));
        for block in &input.emptied {
            mark_block_dirty(cx.world, *block);
        }
    }

    Ok(cx
        .registry
        .restore_player(cx.world, input.uid, &input.envelope, role)?)
}

fn stamp_session(cx: &mut WorldCx<'_>, input: &mut LoginInput, player: Entity) {
    let now = cx.world.resource::<WallClock>().now();
    let raw_language = i32::try_from(input.req.language_type).unwrap_or_default();
    let kind = match input.transfer {
        Some(_) => LoginKind::Transfer,
        None => LoginKind::Fresh,
    };

    cx.world.entity_mut(player).insert((
        input.versions.clone(),
        LoginInfo { kind, is_new: input.is_new },
        PlayerCreatedAt(input.created_at),
        ClientLanguage(LanguageType(raw_language)),
        ClientToken(input.req.client_token),
        LoginPlatform(input.req.platform_type),
        input.protocol_version.clone(),
        LastSave(now),
        LastPing(now),
    ));

    mp::begin_session(cx.world, player, input.epoch);
    if input.is_new {
        cx.registry
            .run_player_hooks(cx.world, PlayerPhase::FirstLogin, player);
    }

    offline::deliver(cx, input.uid, std::mem::take(&mut input.offline_ops));
}

fn online_entry(input: &LoginInput) -> OnlineEntry {
    OnlineEntry {
        world: input.world.clone(),
        session: Some(input.session.clone()),
        epoch: input.epoch,
        account: input.account,
        permissions: input.permissions.clone(),
        created_at: input.created_at,
        account_updated_at: input.account_updated_at.clone(),
        operator: input.operator.clone(),
    }
}

fn login_response(input: &LoginInput, retcode: Retcode) -> PlayerLoginRsp {
    let mut rsp = login_rsp(retcode.0, input.is_new, input.versions.player);
    if let Some(transfer) = &input.transfer {
        rsp.is_transfer = true;
        match transfer.target {
            Target::Player(host) => rsp.target_uid = host.0,
            Target::Own(back) => rsp.target_uid = back.uid.0,
            Target::Home(owner) => rsp.target_home_owner_uid = owner.0,
        }
    }

    rsp
}

/// A login of a player already here, attached or held: the old session goes, the player stays.
pub(crate) fn rebind(cx: &mut WorldCx<'_>, input: LoginInput) -> Result<(), LoginError> {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(input.uid) else {
        return Err(LoginError::NotHere);
    };

    cx.env().login.cancel_hold(input.uid);
    if let Some(old) = cx.detach(input.uid)
        && !old.same_session(&input.session)
    {
        cx.env()
            .sessions
            .kick_session(&old, CloseReason::ServerRelogin);
    }

    let token = ClientToken(input.req.client_token);
    let platform = LoginPlatform(input.req.platform_type);
    let info = LoginInfo { kind: LoginKind::Relogin, is_new: false };
    let now = cx.world.resource::<WallClock>().now();
    // Restamped on every login, as the old `PingClock` would fail the timescale check.
    cx.world
        .entity_mut(player)
        .insert((
            info,
            token,
            platform,
            input.protocol_version.clone(),
            LastPing(now),
        ))
        .remove::<PingClock>();

    let online = online_entry(&input);
    if !attach(cx, &input, player, online) {
        return Ok(());
    }

    mp::begin_session(cx.world, player, input.epoch);
    cx.registry
        .run_player_hooks(cx.world, PlayerPhase::Login, player);

    // world-scene's `Resume` is the owner's; a guest without a host is refused by it and kicked.
    let call = coop::rejoin(cx.world, player).map_or(
        EnterCall::Login(LoginEnterKind::Relogin),
        EnterCall::Arrival,
    );
    let retcode = enter_or_await_born(cx, &input, player, call);
    let version = cx
        .world
        .get::<SaveVersions>(player)
        .map_or(DataVersion(0), |versions| versions.player);
    respond(cx, &input, player, login_rsp(retcode.0, false, version));

    Ok(())
}

/// A player with no avatar gets the born screen, or with `AutoBorn` is born here and enters.
fn enter_or_await_born(
    cx: &mut WorldCx<'_>,
    input: &LoginInput,
    player: Entity,
    call: EnterCall,
) -> Retcode {
    let uid = input.uid;
    let with_player_core = cx
        .registry
        .plugins()
        .contains(&open_shen_player_core::PLUGIN.name);
    let unborn = with_player_core && avatar::count(cx.world, player) == 0;
    if unborn && !auto_born(cx.world, player, uid) {
        cx.world.entity_mut(player).insert(AwaitingBornData);
        let notify = DoSetPlayerBornDataNotify::default();
        cx.world
            .resource_mut::<Outbox>()
            .send(Recipient::Player(uid), notify);
        segment_crc::start(cx.world, player, uid);
        return Retcode::SUCC;
    }

    let join_fail = input.transfer.as_ref().and_then(join_fail);

    match burst_and_enter(cx.world, cx.registry, player, join_fail, call) {
        Ok(()) => {
            segment_crc::start(cx.world, player, uid);
            Retcode::SUCC
        }
        Err(retcode) => {
            refuse_entry(cx.world, uid, retcode);
            retcode
        }
    }
}

/// A transfer that fell back to the own world: `JoinPlayerFailNotify`, or the home's notify.
fn join_fail(transfer: &TransferEntry) -> Option<Packet> {
    let TransferEnter::Fallback(retcode) = transfer.enter else {
        return None;
    };

    let notify = match transfer.target {
        Target::Player(_) | Target::Own(_) => JoinPlayerFailNotify {
            retcode: retcode.0,
            ..JoinPlayerFailNotify::default()
        }
        .into(),
        Target::Home(owner) => JoinHomeWorldFailNotify {
            target_uid: owner.0,
            retcode: retcode.0,
            ..JoinHomeWorldFailNotify::default()
        }
        .into(),
    };

    Some(notify)
}

/// The burst, `join_fail`, then `PlayerEnterSceneNotify`, and only the burst without world-scene.
pub(crate) fn burst_and_enter(
    world: &mut World,
    registry: &Registry,
    player: Entity,
    join_fail: Option<Packet>,
    call: EnterCall,
) -> Result<(), Retcode> {
    registry.run_login_burst(world, player);

    if let (Some(notify), Some(uid)) = (join_fail, world.get::<PlayerUid>(player).copied()) {
        world
            .resource_mut::<Outbox>()
            .send_packet(Recipient::Player(uid.0), notify);
    }

    if !registry
        .plugins()
        .contains(&open_shen_world_scene::PLUGIN.name)
    {
        return Ok(());
    }

    match call {
        EnterCall::Login(kind) => begin_login_enter(world, player, LoginEnter { kind }).map(drop),
        EnterCall::Arrival(arrival) => begin_arrival(world, player, arrival).map(drop),
    }
}

/// The kick waits for the flush, so the client reads the refusal before its session closes.
pub(crate) fn refuse_entry(world: &mut World, uid: Uid, retcode: Retcode) {
    warn!("{uid} could not enter its scene ({retcode:?}), kicked");
    let reason = LeaveReason::Kick(CloseReason::ServerKick);
    defer(world, move |cx| leave_world(cx, uid, reason));
}

/// False when a kick came after the commit, or the session closed while the player entered.
fn attach(
    cx: &mut WorldCx<'_>,
    input: &LoginInput,
    player: Entity,
    mut online: OnlineEntry,
) -> bool {
    let kicked = {
        // Under the kick and grant locks: a later kick or grant finds the player in the locator.
        let kick = lock(&input.kick);
        let granted = lock(&input.granted);
        if let Some(granted) = &*granted {
            online.permissions = granted.clone();
        }

        let grants = Grants(online.permissions.clone());
        cx.world.entity_mut(player).insert(grants);
        cx.env().login.locator.insert(input.uid, online);
        *kick
    };

    cx.attach(input.uid, input.session.clone());
    if let Some(reason) = kicked {
        debug!("{} was kicked while it entered", input.uid.0);
        leave_world(cx, input.uid, LeaveReason::Kick(reason));
        return false;
    }

    let route = Route::InWorld { uid: input.uid, world: input.world.clone() };
    if cx.env().sessions.set_route(&input.session, route) {
        return true;
    }

    debug!("session of {} closed while it entered", input.uid.0);
    let reason = LeaveReason::Disconnect(CloseReason::ClientClose);
    leave_world(cx, input.uid, reason);

    false
}

fn respond(cx: &mut WorldCx<'_>, input: &LoginInput, player: Entity, mut rsp: PlayerLoginRsp) {
    rsp.total_tick_time = cx
        .world
        .get::<TickPivot>(player)
        .map_or(0.0, |pivot| pivot.total_tick_secs);
    let ctx = HandlerCtx {
        uid: input.uid,
        player,
        client_seq: input.req_seq,
        sent_ms: None,
    };
    let rsp = with_versions(rsp, input.hotfix.as_ref());
    cx.world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// Leaves `is_relogin` unset on every reply.
pub(crate) fn login_rsp(retcode: i32, is_new: bool, data_version: DataVersion) -> PlayerLoginRsp {
    PlayerLoginRsp {
        retcode,
        is_new_player: is_new,
        player_data_version: data_version.0,
        // Without it the client drops every `AbilityString` we send as a hash.
        is_use_ability_hash: true,
        ..PlayerLoginRsp::default()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_data::OfflineOpSeq;
    use open_shen_data::{BlobKind, SealedBlob};
    use open_shen_ecs::prelude::{PlayerUid, Recipient, Registrar, Registry, World};
    use open_shen_proto::game::{
        EnterSceneReadyReq, PingRsp, PlayerEnterSceneNotify, PlayerLogoutReq, SceneInitFinishReq,
        SetPlayerBornDataReq,
    };
    use open_shen_proto::{MessageKind, Packet};
    use open_shen_protobuf::Message;
    use open_shen_transport::proto::{
        PlayerPresence, SavePlayerRsp, SaveResult, TunnelSessionOpen,
    };
    use open_shen_transport::tunnel::OutboundBatch;
    use open_shen_types::{AvatarId, FightProp, ItemId, Retcode, Vec3};
    use open_shen_world_combat::{FightProps, HpChange, HpReason, change_hp};
    use open_shen_world_scene::movement::location::PlayerLocation;

    use super::*;
    use crate::config::LoginSaveConfig;
    use crate::login::born::tests as born;
    use crate::login::burst::{RANK_AVATAR, RANK_BASIC};
    use crate::proto::{PartData, PlayerData};
    use crate::runtime::testing::{
        Harness, LEVEL, Sent, big, login_registry, unlaid_preset, within,
    };

    const UID: u32 = 10001;

    fn push(world: &mut World, player: Entity, seq: u32) {
        let uid = world.get::<PlayerUid>(player).unwrap().0;
        let ping = PingRsp { seq, ..PingRsp::default() };
        world
            .resource_mut::<Outbox>()
            .send(Recipient::Player(uid), ping);
    }

    /// Login hooks push seq 1, the burst seq 2 at the basic rank and seq 3 at the avatar rank.
    fn burst_registry() -> Registry {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.persist(LEVEL);
        registrar.on_player(PlayerPhase::Login, |world, player| push(world, player, 1));
        registrar.login_notify(RANK_AVATAR, |world, player| push(world, player, 3));
        registrar.login_notify(RANK_BASIC, |world, player| push(world, player, 2));

        registrar.finish().unwrap()
    }

    /// The pings and the login response session 7 got, in order, up to the response.
    async fn up_to_the_response(harness: &mut Harness) -> Vec<u32> {
        let mut seen = Vec::new();
        loop {
            match harness.gate.next_sent().await {
                Sent::Packet(7, Packet::PingRsp(ping), _) => seen.push(ping.seq),
                Sent::Packet(7, Packet::PlayerLoginRsp(_), _) => return seen,
                _ => {}
            }
        }
    }

    #[test]
    fn a_home_transfer_that_fell_back_names_the_home_in_its_fail_notify() {
        let transfer = TransferEntry {
            target: Target::Home(open_shen_types::Uid(10002)),
            role: open_shen_ecs::prelude::WorldRole::Guest,
            enter: TransferEnter::Fallback(Retcode::HOME_PLAYER_FULL),
        };

        let notify = join_fail(&transfer);

        let Some(Packet::JoinHomeWorldFailNotify(notify)) = notify else {
            panic!("no home fail notify");
        };

        let expected = (10002, Retcode::HOME_PLAYER_FULL.0);
        assert_eq!((notify.target_uid, notify.retcode), expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_new_player_without_avatars_gets_only_the_born_notify_and_the_response() {
        let mut harness = born::stock_harness("").await;
        let kinds = born::to_the_born_screen(&mut harness).await;
        let expected = [
            MessageKind::DoSetPlayerBornDataNotify,
            MessageKind::PlayerLoginRsp,
        ];
        assert_eq!(kinds, expected);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn player_enter_scene_follows_the_burst() {
        let mut harness = born::stock_harness("").await;
        born::born_in(&mut harness).await;
        harness.start_login(8, born::UID);
        harness.node.commit().await;
        let last = MessageKind::PlayerLoginRsp;
        let (kinds, rsp, _) = harness.gate.kinds_until(8, last).await;
        let Packet::PlayerLoginRsp(rsp) = rsp else {
            unreachable!("kinds_until stops at the response");
        };

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert!(rsp.is_use_ability_hash);
        let enter = kinds
            .iter()
            .position(|kind| *kind == MessageKind::PlayerEnterSceneNotify)
            .expect("the relogin enters the scene");
        assert_eq!(enter, kinds.len() - 2, "{kinds:?}");
        for burst in [MessageKind::PlayerDataNotify, MessageKind::AvatarDataNotify] {
            assert!(kinds[..enter].contains(&burst), "{kinds:?}");
        }

        harness.shutdown().await;
    }

    fn kinds(packets: &[Packet]) -> Vec<MessageKind> {
        packets.iter().map(Packet::kind).collect()
    }

    fn scene_entry(packets: &[Packet]) -> Option<&PlayerEnterSceneNotify> {
        packets.iter().find_map(|packet| match packet {
            Packet::PlayerEnterSceneNotify(notify) => Some(&**notify),
            _ => None,
        })
    }

    fn login_rsp(packets: &[Packet]) -> &PlayerLoginRsp {
        match packets.last() {
            Some(Packet::PlayerLoginRsp(rsp)) => rsp,
            _ => unreachable!("packets_until stops at the response"),
        }
    }

    /// Born data on session 7, then the client's ready and init finish, which place the player.
    async fn born_and_placed(harness: &mut Harness) {
        born::to_the_born_screen(harness).await;
        let req = SetPlayerBornDataReq {
            avatar_id: born::HERO,
            nick_name: "Traveler".to_owned(),
            ..SetPlayerBornDataReq::default()
        };

        harness.gate.send_packet(7, req.into(), 2);
        let last = MessageKind::SetPlayerBornDataRsp;
        let packets = harness.gate.packets_until(7, last).await;
        placed(harness, 7, &packets).await;
    }

    /// The client's ready and init finish for the entry in `packets`, which place the player.
    async fn placed(harness: &mut Harness, session: u32, packets: &[Packet]) {
        let token = scene_entry(packets).unwrap().enter_scene_token;
        let ready = EnterSceneReadyReq {
            enter_scene_token: token,
            ..EnterSceneReadyReq::default()
        };

        harness.gate.send_packet(session, ready.into(), 3);
        let init = SceneInitFinishReq {
            enter_scene_token: token,
            ..SceneInitFinishReq::default()
        };

        harness.gate.send_packet(session, init.into(), 4);
        let last = MessageKind::SceneInitFinishRsp;
        let packets = harness.gate.packets_until(session, last).await;
        let Some(Packet::SceneInitFinishRsp(rsp)) = packets.last() else {
            unreachable!("packets_until stops at the response");
        };

        assert_eq!(rsp.retcode, Retcode::SUCC.0);
    }

    async fn stand_at(harness: &Harness, pos: Vec3) {
        let walk = move |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            let mut location = cx.world.get_mut::<PlayerLocation>(player).unwrap();
            location.pos = pos;
            location.last_valid_pos = pos;
        };

        harness.world(UID).run(walk).await.unwrap();
    }

    fn entered_at(packets: &[Packet]) -> Vec3 {
        let pos = scene_entry(packets).unwrap().pos.clone().unwrap();
        Vec3::new(pos.x, pos.y, pos.z)
    }

    /// Logs out on `session`, then logs in again on `session + 1` from the saved blob.
    async fn logged_out_and_loaded(harness: &mut Harness, session: u32) -> Vec<Packet> {
        harness
            .gate
            .send_packet(session, PlayerLogoutReq::default().into(), 5);
        let (blob, version) = born::saved_offline(harness).await;
        harness.start_login(session + 1, UID);
        harness.node.commit().await;
        harness.answer_load(Some(blob), version).await;

        harness
            .gate
            .packets_until(session + 1, MessageKind::PlayerLoginRsp)
            .await
    }

    /// Closes `session` as a killed client would, then logs in on `session + 1` within the hold.
    async fn closed_and_rebound(harness: &mut Harness, session: u32) -> Vec<Packet> {
        let mut batch = OutboundBatch::default();
        batch.session_close(harness.gate.key(session).session, CloseReason::ClientClose);
        harness.gate.tx.send(batch).unwrap();
        let held = harness.dbgate.next_save().await;
        let reply = SavePlayerRsp {
            retcode: Retcode::SUCC.0,
            result: SaveResult::WRITTEN,
            stored_data_version: held.message.data_version,
            ..SavePlayerRsp::default()
        };

        held.reply(&reply).await.unwrap();
        harness.start_login(session + 1, UID);
        harness.node.commit().await;

        harness
            .gate
            .packets_until(session + 1, MessageKind::PlayerLoginRsp)
            .await
    }

    #[tokio::test(start_paused = true)]
    async fn a_born_player_loaded_from_its_save_enters_where_it_logged_out() {
        let mut harness = born::stock_harness("").await;
        born_and_placed(&mut harness).await;
        let walked = Vec3::new(100.0, 200.0, 300.0);
        stand_at(&harness, walked).await;
        let packets = logged_out_and_loaded(&mut harness, 7).await;
        let (kinds, rsp) = (kinds(&packets), login_rsp(&packets));
        assert_eq!((rsp.retcode, rsp.is_new_player), (Retcode::SUCC.0, false));
        assert!(
            !kinds.contains(&MessageKind::DoSetPlayerBornDataNotify),
            "{kinds:?}"
        );
        let last = [
            MessageKind::PlayerEnterSceneNotify,
            MessageKind::PlayerLoginRsp,
        ];
        assert!(kinds.ends_with(&last), "{kinds:?}");
        for burst in [MessageKind::PlayerDataNotify, MessageKind::AvatarDataNotify] {
            assert!(kinds.contains(&burst), "{kinds:?}");
        }

        assert_eq!(entered_at(&packets), walked);

        let further = Vec3::new(110.0, 200.0, 310.0);
        placed(&mut harness, 8, &packets).await;
        stand_at(&harness, further).await;
        let packets = logged_out_and_loaded(&mut harness, 8).await;
        assert_eq!(entered_at(&packets), further);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_player_logging_in_again_enters_where_it_last_stood() {
        let mut harness = born::stock_harness("").await;
        born_and_placed(&mut harness).await;
        let walked = Vec3::new(100.0, 200.0, 300.0);
        stand_at(&harness, walked).await;
        let packets = closed_and_rebound(&mut harness, 7).await;
        assert_eq!(login_rsp(&packets).retcode, Retcode::SUCC.0);
        assert_eq!(entered_at(&packets), walked);

        let further = Vec3::new(110.0, 200.0, 310.0);
        placed(&mut harness, 8, &packets).await;
        stand_at(&harness, further).await;
        let packets = closed_and_rebound(&mut harness, 8).await;
        assert_eq!(entered_at(&packets), further);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_held_player_logging_in_again_gets_its_live_avatar_hp_after_the_burst() {
        let mut harness = born::stock_harness("").await;
        born::born_in(&mut harness).await;
        let full = MessageKind::AvatarFightPropNotify;
        harness.gate.kinds_until(7, full).await;
        let hurt = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            let hero = avatar::by_id(cx.world, player, AvatarId(born::HERO)).unwrap();
            let fall = HpChange::new(-50.0, HpReason::SubFall);
            change_hp(cx.world, hero, fall);
            let props = cx.world.get::<FightProps>(hero).unwrap();

            (props.cur_hp(), props.max_hp())
        };

        let (hp, max) = harness.world(UID).run(hurt).await.unwrap();
        assert!(hp < max);

        let packets = closed_and_rebound(&mut harness, 7).await;

        let kinds = kinds(&packets);
        let at = |kind| kinds.iter().position(|sent| *sent == kind);
        let (data, props) = (at(MessageKind::AvatarDataNotify), at(full));
        assert!(data.is_some() && data < props, "{kinds:?}");
        assert!(props < at(MessageKind::PlayerEnterSceneNotify), "{kinds:?}");
        let Some(Packet::AvatarFightPropNotify(notify)) = packets.iter().find(|p| p.kind() == full)
        else {
            unreachable!("the kinds hold it");
        };

        assert_eq!(
            notify.fight_prop_map.get(&FightProp::CurHp.code()),
            Some(&hp)
        );
        let Some(Packet::AvatarDataNotify(data)) = packets
            .iter()
            .find(|packet| packet.kind() == MessageKind::AvatarDataNotify)
        else {
            unreachable!("the kinds hold it");
        };

        let shown = data.avatar_list[0]
            .fight_prop_map
            .get(&FightProp::CurHp.code());
        assert_eq!(shown, Some(&hp));
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_saved_player_logging_in_gets_its_saved_avatar_hp_after_the_burst() {
        let mut harness = born::stock_harness("").await;
        born_and_placed(&mut harness).await;
        let hurt = |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            let hero = avatar::by_id(cx.world, player, AvatarId(born::HERO)).unwrap();
            change_hp(cx.world, hero, HpChange::new(-50.0, HpReason::SubFall));
            let props = cx.world.get::<FightProps>(hero).unwrap();

            (props.cur_hp(), props.max_hp())
        };

        let (hp, max) = harness.world(UID).run(hurt).await.unwrap();
        assert!(hp < max);

        let packets = logged_out_and_loaded(&mut harness, 7).await;

        let full = MessageKind::AvatarFightPropNotify;
        let mut sent = kinds(&packets);
        let notify = match packets.iter().find(|packet| packet.kind() == full) {
            Some(notify) => notify.clone(),
            None => {
                let (rest, notify, _) = harness.gate.kinds_until(8, full).await;
                sent.extend(rest);
                notify
            }
        };

        let at = |kind| sent.iter().position(|kind_sent| *kind_sent == kind);
        let data = at(MessageKind::AvatarDataNotify);
        assert!(data.is_some() && data < at(full), "{sent:?}");
        let Packet::AvatarFightPropNotify(notify) = notify else {
            unreachable!("the notify is an `AvatarFightPropNotify`");
        };

        assert_eq!(
            notify.fight_prop_map.get(&FightProp::CurHp.code()),
            Some(&hp)
        );
        let Some(Packet::AvatarDataNotify(data)) = packets
            .iter()
            .find(|packet| packet.kind() == MessageKind::AvatarDataNotify)
        else {
            unreachable!("the burst holds it");
        };

        let shown = data.avatar_list[0]
            .fight_prop_map
            .get(&FightProp::CurHp.code());
        assert_eq!(shown, Some(&hp));
        harness.shutdown().await;
    }

    async fn tick_to(harness: &Harness, total_tick_secs: f64) {
        let tick = move |cx: &mut WorldCx<'_>| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            let mut pivot = cx.world.get_mut::<TickPivot>(player).unwrap();
            pivot.total_tick_secs = total_tick_secs;
        };

        harness.world(UID).run(tick).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn the_login_response_carries_the_highest_total_tick_time_seen() {
        let mut harness = born::stock_harness("").await;
        born_and_placed(&mut harness).await;
        tick_to(&harness, 3_630.5).await;
        let packets = logged_out_and_loaded(&mut harness, 7).await;
        assert_eq!(login_rsp(&packets).total_tick_time, 3_630.5);

        placed(&mut harness, 8, &packets).await;
        tick_to(&harness, 4_000.0).await;
        let packets = closed_and_rebound(&mut harness, 8).await;
        assert_eq!(login_rsp(&packets).total_tick_time, 4_000.0);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_saved_player_that_cannot_enter_its_scene_is_answered_then_kicked() {
        let mut harness = born::stock_harness_on(unlaid_preset()).await;
        born::to_the_born_screen(&mut harness).await;
        born::set_born(&mut harness, born::HERO, 2).await;
        let (blob, version) = born::saved_offline(&mut harness).await;
        harness.start_login(8, UID);
        harness.node.commit().await;
        harness.answer_load(Some(blob), version).await;
        let packets = harness
            .gate
            .packets_until(8, MessageKind::PlayerLoginRsp)
            .await;
        let kinds = kinds(&packets);
        assert_eq!(login_rsp(&packets).retcode, Retcode::NOT_FOUND_CONFIG.0);
        assert!(
            !kinds.contains(&MessageKind::DoSetPlayerBornDataNotify),
            "{kinds:?}"
        );
        assert!(scene_entry(&packets).is_none(), "{kinds:?}");
        assert_eq!(harness.gate.closed(8).await, CloseReason::ServerKick);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn packets_pushed_before_the_burst_are_dropped() {
        let mut harness = Harness::new(burst_registry(), LoginSaveConfig::default()).await;
        harness.start_login(7, UID);
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        assert_eq!(up_to_the_response(&mut harness).await, [2, 3]);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_login_response_is_the_last_packet_of_the_batch() {
        let mut harness = Harness::new(burst_registry(), LoginSaveConfig::default()).await;
        harness.start_login(7, UID);
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        up_to_the_response(&mut harness).await;
        let next = tokio::time::timeout(Duration::from_secs(1), harness.gate.next_sent());
        assert!(next.await.is_err(), "nothing follows the response");
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_player_carries_its_creation_time_and_client_language() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.gate.open_login(7, UID, 7);
        let req = PlayerLoginReq {
            language_type: 2,
            client_token: 7,
            ..PlayerLoginReq::default()
        };

        harness.gate.send_packet(7, req.into(), 1);
        harness.node.commit().await;
        harness.answer_load(None, 0).await;
        harness.gate.login_rsp(7).await;
        let carried = harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let created = cx.world.get::<PlayerCreatedAt>(player).copied();
                (created, cx.world.get::<ClientLanguage>(player).copied())
            })
            .await
            .unwrap();
        let expected = (
            Some(PlayerCreatedAt(UnixMillis(42))),
            Some(ClientLanguage(LanguageType(2))),
        );
        assert_eq!(carried, expected);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_fresh_login_stamps_the_last_ping_at_the_login_time() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.log_in_new(7, UID).await;

        let stamps = harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                let last_ping = cx.world.get::<LastPing>(player).map(|last| last.0);
                let last_save = cx.world.get::<LastSave>(player).map(|last| last.0);
                (last_ping, last_save)
            })
            .await
            .unwrap();
        assert!(stamps.0.is_some() && stamps.0 == stamps.1, "{stamps:?}");
        harness.shutdown().await;
    }

    async fn protocol_version(harness: &Harness) -> Option<ProtocolVersion> {
        let world = harness.world(UID);
        let read = world.run(|cx| {
            let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
            cx.world.get::<ProtocolVersion>(player).cloned()
        });

        read.await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn the_player_carries_its_sessions_protocol_version() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        for (session, name) in [(7, "v70"), (8, "v72")] {
            let open = TunnelSessionOpen {
                uid: UID,
                account_id: UID,
                login_epoch: u64::from(session),
                protocol_version: name.to_owned(),
                ..TunnelSessionOpen::default()
            };

            harness.gate.open_with(session, &open, None);
            let req = PlayerLoginReq { client_token: session, ..PlayerLoginReq::default() };
            harness.gate.send_packet(session, req.into(), 1);
            harness.node.commit().await;
            if session == 7 {
                harness.answer_load(None, 0).await;
            }

            harness.gate.login_rsp(session).await;
            let carried = protocol_version(&harness).await;
            assert_eq!(carried, Some(ProtocolVersion(name.to_owned())));
        }

        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_rebind_with_the_same_client_token_leaves_is_relogin_unset() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        for session in [7, 8] {
            harness.gate.open_login(session, UID, u64::from(session));
            let req = PlayerLoginReq { client_token: 7, ..PlayerLoginReq::default() };
            harness.gate.send_packet(session, req.into(), 1);
            harness.node.commit().await;
            if session == 7 {
                harness.answer_load(None, 0).await;
            }

            let (rsp, _) = harness.gate.login_rsp(session).await;
            assert!(!rsp.is_relogin);
        }

        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_restore_leaves_no_player_and_no_session() {
        let mut harness = Harness::new(login_registry(), LoginSaveConfig::default()).await;
        harness.start_login(7, UID);
        harness.node.commit().await;
        let newer = PlayerData {
            format: 1,
            parts: vec![PartData {
                tag: LEVEL.tag.to_owned(),
                version: u32::from(LEVEL.schema.0) + 1,
                bytes: 9u32.to_le_bytes().to_vec(),
                ..PartData::default()
            }],
            ..PlayerData::default()
        };

        let blob = SealedBlob::seal(BlobKind::Player, &newer.encode_to_vec()).unwrap();
        harness.answer_load(Some(blob.as_bytes().to_vec()), 5).await;
        let (rsp, _) = harness.gate.login_rsp(7).await;
        assert_eq!(rsp.retcode, Retcode::LOGIN_INIT_FAIL.0);
        assert_eq!(harness.gate.closed(7).await, CloseReason::ServerKick);
        let offline = harness.node.next_status().await;
        assert_eq!(offline.presence, PlayerPresence::OFFLINE);
        assert!(harness.env.sessions.route(harness.gate.key(7)).is_none());
        assert!(harness.env.login.locator.get(Uid(UID)).is_none());
        let world = harness.env.directory.get(big(UID)).unwrap();
        let present = world
            .run(|cx| cx.world.resource::<PlayerIndex>().get(Uid(UID)).is_some())
            .await
            .unwrap();
        assert!(!present);
        harness.shutdown().await;
    }

    #[tokio::test(start_paused = true)]
    async fn offline_ops_apply_before_the_burst_shows_the_state() {
        let mut harness = born::stock_harness("").await;
        born_and_placed(&mut harness).await;
        harness
            .gate
            .send_packet(7, PlayerLogoutReq::default().into(), 5);
        let (blob, version) = born::saved_offline(&mut harness).await;
        let sword = offline::tests::grant_of(ItemId(born::HERO_WEAPON), 1, 0);
        harness
            .dbgate
            .queue_offline_ops(&[offline::tests::row(1, &sword)]);
        harness.start_login(8, UID);
        harness.node.commit().await;
        harness.answer_load(Some(blob), version).await;
        let packets = harness
            .gate
            .packets_until(8, MessageKind::PlayerLoginRsp)
            .await;
        let kinds = kinds(&packets);
        assert!(
            !kinds.contains(&MessageKind::StoreItemChangeNotify),
            "{kinds:?}"
        );
        let store = packets.iter().find_map(|packet| match packet {
            Packet::PlayerStoreNotify(store) => Some(store),
            _ => None,
        });

        let swords = store
            .expect("the burst lists the store")
            .item_list
            .iter()
            .filter(|item| item.item_id == born::HERO_WEAPON)
            .count();
        assert_eq!(swords, 2);
        harness.shutdown().await;
    }

    async fn offline_harness(registry: Registry, ops: &[OfflineOpRow]) -> Harness {
        let login_save = LoginSaveConfig::default();
        let table = offline::tests::grant_table();
        let harness = Harness::with_offline_ops(registry, login_save, table).await;
        harness.dbgate.queue_offline_ops(ops);

        harness
    }

    #[tokio::test(start_paused = true)]
    async fn a_parked_op_holds_later_ops_without_failing_the_login() {
        use offline::tests::{REFUSED, grant_op, row};
        let ops = [row(1, &grant_op(4, REFUSED)), row(2, &grant_op(3, 0))];
        let mut harness = offline_harness(login_registry(), &ops).await;
        let rsp = harness.log_in_new(7, UID).await;
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        let none = (0, OfflineOpSeq(0));
        assert_eq!(offline::tests::state(&harness).await, none);
        offline::tests::answer_park(&mut harness, Retcode::SUCC).await;
        within(async {
            while offline::tests::state(&harness).await != (3, OfflineOpSeq(2)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        })
        .await;
        harness.shutdown().await;
    }

    /// Runtime only: what the test grant handler had added when the `Login` hooks ran.
    #[derive(Component)]
    struct GrantedAtLogin(u32);

    #[tokio::test(start_paused = true)]
    async fn the_login_hook_runs_after_the_offline_ops() {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.on_player(PlayerPhase::Login, |world, player| {
            let granted = world.get::<offline::tests::Granted>(player);
            let granted = GrantedAtLogin(granted.map_or(0, |granted| granted.0));
            world.entity_mut(player).insert(granted);
        });

        let ops = [offline::tests::row(1, &offline::tests::grant_op(3, 0))];
        let mut harness = offline_harness(registrar.finish().unwrap(), &ops).await;
        harness.log_in_new(7, UID).await;
        let seen = harness
            .world(UID)
            .run(|cx| {
                let player = cx.world.resource::<PlayerIndex>().get(Uid(UID)).unwrap();
                cx.world.get::<GrantedAtLogin>(player).map(|seen| seen.0)
            })
            .await
            .unwrap();
        assert_eq!(seen, Some(3));
        harness.shutdown().await;
    }
}
