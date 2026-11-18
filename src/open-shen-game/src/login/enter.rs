//! Entering the world, on the world task: restore, the silent stage, the burst, the response.

use std::num::NonZeroU64;
use std::sync::Arc;

use open_shen_ecs::prelude::{
    Component, Entity, HandlerCtx, Outbox, PlayerIndex, PlayerPhase, SaveEnvelope, WallClock,
    WorldRole,
};
use open_shen_proto::game::{LanguageType, PlayerLoginReq, PlayerLoginRsp};
use open_shen_types::{AccountId, ClientSeq, CloseReason, Uid, UnixMillis};
use tracing::debug;

use super::driver::LoginError;
use super::language::{ClientLanguage, PlayerCreatedAt};
use super::ping::LastPing;
use super::{OnlineEntry, lock};
use crate::runtime::{Route, SessionRef, WorldCx, WorldHandle};
use crate::save::cadence::{self, LastSave};
use crate::save::{LeaveReason, SaveVersions, leave_world};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginKind {
    Fresh,
    Relogin,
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

#[derive(Clone)]
pub(crate) struct LoginInput {
    pub uid: Uid,
    pub session: SessionRef,
    pub world: WorldHandle,
    pub epoch: NonZeroU64,
    pub account: AccountId,
    pub created_at: UnixMillis,
    pub req_seq: ClientSeq,
    pub req: PlayerLoginReq,
    pub is_new: bool,
    pub envelope: Arc<SaveEnvelope>,
    pub versions: SaveVersions,
    pub kick: Arc<std::sync::Mutex<Option<CloseReason>>>,
}

/// Everything restore and the login hooks push for this player is dropped: the burst says it all.
pub(crate) fn enter_world(cx: &mut WorldCx<'_>, input: LoginInput) -> Result<(), LoginError> {
    let mark = cx.world.resource::<Outbox>().len();
    let player =
        cx.registry
            .restore_player(cx.world, input.uid, &input.envelope, WorldRole::Owner)?;
    let now = cx.world.resource::<WallClock>().now();
    let raw_language = i32::try_from(input.req.language_type).unwrap_or_default();
    cx.world.entity_mut(player).insert((
        input.versions,
        LoginInfo {
            kind: LoginKind::Fresh,
            is_new: input.is_new,
        },
        PlayerCreatedAt(input.created_at),
        ClientLanguage(LanguageType(raw_language)),
        ClientToken(input.req.client_token),
        LastSave(now),
    ));
    if input.is_new {
        cx.registry
            .run_player_hooks(cx.world, PlayerPhase::FirstLogin, player);
    }
    cx.registry
        .run_player_hooks(cx.world, PlayerPhase::Login, player);
    cx.world.resource_mut::<Outbox>().truncate(mark);
    let check_every = cx.env().login.config.check_interval();
    cadence::start(cx.world, player, check_every);
    let online = OnlineEntry {
        world: input.world.clone(),
        session: Some(input.session.clone()),
        epoch: input.epoch,
        account: input.account,
        created_at: input.created_at,
    };
    if !attach(cx, &input, online) {
        return Ok(());
    }
    cx.registry.run_login_burst(cx.world, player);
    respond(cx, &input, player, login_rsp(0, input.is_new, false));
    Ok(())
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
    let is_relogin = cx.world.get::<ClientToken>(player) == Some(&token);
    let info = LoginInfo {
        kind: LoginKind::Relogin,
        is_new: false,
    };
    // The old session's ping time would time the new one out before it ever pinged.
    cx.world
        .entity_mut(player)
        .insert((info, token))
        .remove::<LastPing>();
    let online = OnlineEntry {
        world: input.world.clone(),
        session: Some(input.session.clone()),
        epoch: input.epoch,
        account: input.account,
        created_at: input.created_at,
    };
    if !attach(cx, &input, online) {
        return Ok(());
    }
    cx.registry
        .run_player_hooks(cx.world, PlayerPhase::Login, player);
    cx.registry.run_login_burst(cx.world, player);
    respond(cx, &input, player, login_rsp(0, false, is_relogin));
    Ok(())
}

/// False when a kick came after the commit, or the session closed while the player entered.
fn attach(cx: &mut WorldCx<'_>, input: &LoginInput, online: OnlineEntry) -> bool {
    let kicked = {
        // Under the kick lock: a later kick finds the player in the locator instead.
        let kick = lock(&input.kick);
        cx.env().login.locator.insert(input.uid, online);
        *kick
    };
    cx.attach(input.uid, input.session.clone());
    if let Some(reason) = kicked {
        debug!("{} was kicked while it entered", input.uid.0);
        leave_world(cx, input.uid, LeaveReason::Kick(reason));
        return false;
    }
    let route = Route::InWorld {
        uid: input.uid,
        world: input.world.clone(),
    };
    if cx.env().sessions.set_route(&input.session, route) {
        return true;
    }
    debug!("session of {} closed while it entered", input.uid.0);
    let reason = LeaveReason::Disconnect(CloseReason::ClientClose);
    leave_world(cx, input.uid, reason);
    false
}

fn respond(cx: &mut WorldCx<'_>, input: &LoginInput, player: Entity, rsp: PlayerLoginRsp) {
    let ctx = HandlerCtx {
        uid: input.uid,
        player,
        client_seq: input.req_seq,
    };
    cx.world.resource_mut::<Outbox>().respond(&ctx, rsp);
}

/// Version and resource fields stay default until the region's version config reaches the game.
pub(crate) fn login_rsp(retcode: i32, is_new: bool, is_relogin: bool) -> PlayerLoginRsp {
    PlayerLoginRsp {
        retcode,
        is_new_player: is_new,
        is_relogin,
        ..PlayerLoginRsp::default()
    }
}
