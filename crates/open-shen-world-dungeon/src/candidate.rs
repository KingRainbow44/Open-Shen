//! Official `DungeonCandidateTeam`: the host's co-op domain lobby, one per world.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_proto::game::{
    DungeonCandidateTeamChangeAvatarReq, DungeonCandidateTeamChangeAvatarRsp,
    DungeonCandidateTeamCreateReq, DungeonCandidateTeamCreateRsp,
    DungeonCandidateTeamDismissNotify, DungeonCandidateTeamDismissReason,
    DungeonCandidateTeamInviteNotify, DungeonCandidateTeamInviteReq, DungeonCandidateTeamInviteRsp,
    DungeonCandidateTeamKickReq, DungeonCandidateTeamKickRsp, DungeonCandidateTeamLeaveReq,
    DungeonCandidateTeamLeaveRsp, DungeonCandidateTeamPlayerLeaveNotify,
    DungeonCandidateTeamPlayerLeaveReason, DungeonCandidateTeamRefuseNotify,
    DungeonCandidateTeamReplyInviteReq, DungeonCandidateTeamReplyInviteRsp,
    DungeonCandidateTeamSetChangingAvatarReq, DungeonCandidateTeamSetChangingAvatarRsp,
    DungeonCandidateTeamSetReadyReq, DungeonCandidateTeamSetReadyRsp, Retcode,
};
use open_shen_resources::ScenePointKind;
use open_shen_types::{
    DungeonId, Guid, LifeState, PointId, SceneId, SceneType, Uid, UnixMillis, Vec3,
};
use open_shen_world_combat::{AvatarDied, Life};
use open_shen_world_scene::enter::{
    ScenePresence, TransferDest, TransferReason, begin_transfer, can_transfer,
};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::events::LeftScene;
use open_shen_world_scene::team::current_avatar;
use open_shen_world_scene::world::{WorldMode, WorldState};
use tracing::debug;

use crate::def::{DungeonDef, DungeonKind, HACHI, Involve};
use crate::instance::dungeon_of;

const INVITE_VALID_PARAM: &str = "CONST_VALUE_DUNGEON_CANDIDATE_INVITE_VAILD_TIME_SEC";
/// Official `resetAll` falls back to it when the const row is missing.
const DEFAULT_INVITE_VALID_SEC: u32 = 10;
const NEED_TRANS_DISTANCE_PARAM: &str = "CONST_VALUE_DUNGEON_INVITE_NEED_TRANS_DISTANCE";
/// Official's accept falls back to it when the const row is missing.
const DEFAULT_NEED_TRANS_DISTANCE_M: u32 = 10;
const SLOTS: u32 = 4;
/// Official `match_type` of a team made at a dungeon entrance.
pub const MATCH_TYPE_REQUEST: u32 = 1;

/// Runtime only; `dungeon_id` `None` means no team.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct CandidateTeam {
    pub dungeon_id: Option<DungeonId>,
    pub entry_point: Option<(SceneId, PointId)>,
    pub player_limit: u32,
    /// The first is the leader.
    pub members: Vec<CandidateMember>,
    pub invites: BTreeMap<Uid, Invite>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateMember {
    pub uid: Uid,
    /// One per slot, `None` an empty one.
    pub avatars: Vec<Option<Guid>>,
    pub state: MemberState,
}

/// Base `DungeonCandidateTeamPlayerState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MemberState {
    #[default]
    Idle,
    ChangingAvatar,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invite {
    pub expires_at: UnixMillis,
    pub state: InviteState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InviteState {
    Sent,
    Accepted,
    Refused,
}

/// Official `checkEnterActivityDungeon` for a player.
pub type ActivityCheck = fn(&World, Entity, DungeonId) -> Result<(), Retcode>;

/// Crates above this one register in their `init_world`; with none, nothing refuses.
#[derive(Resource, Default)]
pub struct CandidateChecks {
    /// Official `isAnyGalleryStarted`, asked of the creator's scene.
    pub gallery_started: Vec<fn(&World, Entity) -> bool>,
    /// Asked only for `runs_candidate_activity_check` kinds, by the team and by a lone entry.
    pub activity: Vec<ActivityCheck>,
}

/// Official `notifyTeamInfo`: the seam sends `DungeonCandidateTeamInfoNotify` with avatar infos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CandidateTeamChanged;

impl Event for CandidateTeamChanged {}

/// A leader's invite went out; 071 takes the leader out of matching.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CandidateTeamStarted {
    pub host: Uid,
}

impl Event for CandidateTeamStarted {}

/// The accepted member's jump to the entrance, queued so it follows the seam's info notify.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct InviteAcceptMove {
    uid: Uid,
    dest: TransferDest,
}

impl Event for InviteAcceptMove {}

/// Official `getPlayerSlotCount`: four slots shared out, the leader takes the remainder.
pub fn slot_count(players: u32, is_leader: bool) -> u32 {
    if players == 0 {
        return 0;
    }
    let share = SLOTS / players;
    if is_leader {
        share + SLOTS % players
    } else {
        share
    }
}

/// Official `enterDungeon`'s team checks: `None` without a team, else every member, leader first.
pub fn team_players(
    world: &World,
    leader: Entity,
    dungeon: DungeonId,
) -> Result<Option<Vec<Entity>>, Retcode> {
    let team = world.resource::<CandidateTeam>();
    let Some(team_dungeon) = team.dungeon_id else {
        return Ok(None);
    };
    // Official refuses; the 7.2 client cannot send the leave request, so the leader goes alone.
    if team_dungeon != dungeon {
        return Ok(None);
    }
    let index = world.resource::<PlayerIndex>();
    let present: Vec<(&CandidateMember, Entity)> = team
        .members
        .iter()
        .filter_map(|member| Some((member, index.get(member.uid)?)))
        .collect();
    let players: Vec<Entity> = present.iter().map(|(_, player)| *player).collect();
    if players.len() > 1 {
        let def = DungeonDef::resolve(world.resource::<GameData>(), team_dungeon)
            .map_err(|_| Retcode::FAIL)?;
        let below = players[1..]
            .iter()
            .any(|player| below_level_limit(world, *player, &def));
        if below {
            return Err(Retcode::DUNGEON_CANDIDATE_TEAM_SOMEONE_LEVEL_LIMIT);
        }
    }
    if players.first() != Some(&leader) {
        return Err(Retcode::FAIL);
    }
    if present
        .iter()
        .any(|(member, _)| member.state != MemberState::Ready)
    {
        return Err(Retcode::DUNGEON_CANDIDATE_TEAM_NOT_ALL_READY);
    }
    if has_repeat_avatar(world, team) {
        return Err(Retcode::DUNGEON_CANDIDATE_TEAM_HAS_REPEAT_AVATAR);
    }
    Ok(Some(players))
}

fn below_level_limit(world: &World, player: Entity, def: &DungeonDef) -> bool {
    world.get::<PlayerLevel>(player).map_or(0, |level| level.0) < def.limit_level
}

/// Official `isHasRepeatAvatar`: by avatar id across every member's slots.
fn has_repeat_avatar(world: &World, team: &CandidateTeam) -> bool {
    let mut seen = Vec::new();
    for guid in team
        .members
        .iter()
        .flat_map(|member| member.avatars.iter().flatten())
    {
        let Some(avatar) =
            avatar_entity(world, *guid).and_then(|avatar| world.get::<Avatar>(avatar))
        else {
            continue;
        };
        if seen.contains(&avatar.avatar_id) {
            return true;
        }
        seen.push(avatar.avatar_id);
    }
    false
}

/// Official `getPlayerChooseAvatarMap`: filled slots whose avatar still exists; none, no entry.
pub fn chosen_avatars(world: &World) -> BTreeMap<Uid, Vec<Guid>> {
    let mut chosen = BTreeMap::new();
    for member in &world.resource::<CandidateTeam>().members {
        let guids: Vec<Guid> = member
            .avatars
            .iter()
            .flatten()
            .copied()
            .filter(|guid| avatar_entity(world, *guid).is_some())
            .collect();
        if !guids.is_empty() {
            chosen.insert(member.uid, guids);
        }
    }

    chosen
}

/// After the team entered: official `resetAll` without a notify.
pub fn disband_entered(world: &mut World) {
    *world.resource_mut::<CandidateTeam>() = CandidateTeam::default();
}

fn avatar_entity(world: &World, guid: Guid) -> Option<Entity> {
    world.get_resource::<GuidIndex>()?.get(guid)
}

/// Official `isInMpMode` for the host: the world's flag, which counts no players, held or gone.
fn is_host_in_mp(world: &World, uid: Uid) -> bool {
    world.resource::<WorldOwner>().uid == uid
        && world.resource::<WorldState>().mode == WorldMode::Multi
}

fn is_member(world: &World, uid: Uid) -> bool {
    world
        .resource::<CandidateTeam>()
        .members
        .iter()
        .any(|member| member.uid == uid)
}

fn is_leader(team: &CandidateTeam, uid: Uid) -> bool {
    team.members.first().is_some_and(|member| member.uid == uid)
}

fn is_full(team: &CandidateTeam) -> bool {
    team.members.len() >= team.player_limit as usize
}

/// Official `canJoinTeam`: alive; its formal (not a trial avatar) check is not built.
fn can_join(world: &World, avatar: Entity) -> bool {
    world
        .get::<Life>(avatar)
        .is_none_or(|life| life.state == LifeState::Alive)
}

/// Official `getPlayerCandidateAvatar`: the current avatar, then the rest of the team.
fn candidate_avatars(world: &World, player: Entity) -> Vec<(Guid, Entity)> {
    let Some(team) = world.get::<ActiveTeam>(player) else {
        return Vec::new();
    };
    std::iter::once(team.current)
        .chain(team.avatars.iter().copied())
        .filter_map(|avatar| Some((world.get::<ObjectGuid>(avatar)?.0, avatar)))
        .collect()
}

fn has_valid_avatar(world: &World, player: Entity) -> bool {
    candidate_avatars(world, player)
        .iter()
        .any(|(_, avatar)| can_join(world, *avatar))
}

/// Official `refreshAllPlayerSlotInfo`: resize every member's slots, then fill the empty ones.
fn refresh_slots(world: &World, team: &mut CandidateTeam) {
    let index = world.resource::<PlayerIndex>();
    team.members
        .retain(|member| index.get(member.uid).is_some());
    let players = team.members.len() as u32;
    for (n, member) in team.members.iter_mut().enumerate() {
        let slots = slot_count(players, n == 0) as usize;
        member.avatars.resize(slots, None);
        let player = index.get(member.uid).expect("kept above");
        for (guid, avatar) in candidate_avatars(world, player) {
            let chosen = member.avatars.contains(&Some(guid));
            let empty = member.avatars.iter_mut().find(|slot| slot.is_none());
            if let Some(empty) = empty
                && !chosen
                && can_join(world, avatar)
            {
                *empty = Some(guid);
            }
        }
    }
}

/// Official `addPlayer`: idle, then everyone's slots refreshed.
fn add_member(world: &World, team: &mut CandidateTeam, uid: Uid) -> Result<(), Retcode> {
    if is_full(team) || team.members.iter().any(|member| member.uid == uid) {
        return Err(Retcode::FAIL);
    }
    team.members.push(CandidateMember {
        uid,
        avatars: Vec::new(),
        state: MemberState::Idle,
    });
    refresh_slots(world, team);
    Ok(())
}

fn member_uids(team: &CandidateTeam) -> Vec<Uid> {
    team.members.iter().map(|member| member.uid).collect()
}

fn invite_valid_ms(world: &World) -> i64 {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let sec = consts
        .u32_at(INVITE_VALID_PARAM, 0)
        .unwrap_or(DEFAULT_INVITE_VALID_SEC);
    i64::from(sec) * 1000
}

fn gallery_started(world: &World, player: Entity) -> bool {
    let Some(presence) = world.get::<ScenePresence>(player) else {
        return false;
    };
    let hooks = &world.resource::<CandidateChecks>().gallery_started;
    hooks.iter().any(|started| started(world, presence.scene))
}

/// Official `checkEnterSpecialDungeon`'s activity check, for the team and a lone entry alike.
pub(crate) fn check_activity(
    world: &World,
    player: Entity,
    dungeon_id: DungeonId,
    kind: &DungeonKind,
) -> Result<(), Retcode> {
    if !kind.runs_candidate_activity_check() {
        return Ok(());
    }
    for check in &world.resource::<CandidateChecks>().activity {
        check(world, player, dungeon_id)?;
    }
    Ok(())
}

fn retcode(result: Result<(), Retcode>) -> i32 {
    result.err().unwrap_or(Retcode::SUCC).0
}

/// Official `onDungeonCandidateTeamCreateReq`; an older team is replaced without a word.
pub(crate) fn on_create(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamCreateReq,
) -> DungeonCandidateTeamCreateRsp {
    let retcode = retcode(create(world, ctx, &req));
    DungeonCandidateTeamCreateRsp {
        retcode,
        ..DungeonCandidateTeamCreateRsp::default()
    }
}

fn create(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &DungeonCandidateTeamCreateReq,
) -> Result<(), Retcode> {
    if !is_host_in_mp(world, ctx.uid) {
        return Err(Retcode::FAIL);
    }
    let def = team_dungeon(world, DungeonId(req.dungeon_id))?;
    let scene_id = world
        .get::<ScenePresence>(ctx.player)
        .ok_or(Retcode::FAIL)?
        .scene_id;
    let point_id = PointId(req.point_id);
    let entrance = world
        .resource::<GameData>()
        .0
        .scene()
        .points
        .get(&scene_id)
        .and_then(|points| points.get(point_id))
        .is_some_and(|point| point.kind == ScenePointKind::DungeonEntry);
    if !entrance {
        return Err(Retcode::FAIL);
    }

    let team = led_team(world, ctx.player, ctx.uid, &def, Some((scene_id, point_id)))?;
    *world.resource_mut::<CandidateTeam>() = team;
    emit(world, CandidateTeamChanged);
    Ok(())
}

/// GM stand-in for a lobby the 7.2 client cannot open; gives the member count.
pub fn form_by_gm(
    world: &mut World,
    host: Entity,
    dungeon_id: DungeonId,
) -> Result<usize, Retcode> {
    let uid = world.get::<PlayerUid>(host).ok_or(Retcode::FAIL)?.0;
    // A held guest has no client to enter with, so it neither counts for MP nor joins.
    let mut others: Vec<(Uid, Entity)> = world
        .resource::<PlayerIndex>()
        .iter()
        .filter(|(other, player)| *other != uid && world.get::<Disconnected>(*player).is_none())
        .collect();
    if world.resource::<WorldOwner>().uid != uid || others.is_empty() {
        return Err(Retcode::FAIL);
    }

    let def = team_dungeon(world, dungeon_id)?;
    let mut team = led_team(world, host, uid, &def, None)?;

    others.sort_unstable_by_key(|(other, _)| *other);
    for (other, player) in others {
        if !invite_reaches(world, player, &def)
            || below_level_limit(world, player, &def)
            || add_member(world, &mut team, other).is_err()
        {
            continue;
        }
        if let Some(member) = team.members.last_mut() {
            member.state = MemberState::Ready;
        }
    }

    let members = team.members.len();
    *world.resource_mut::<CandidateTeam>() = team;
    emit(world, CandidateTeamChanged);
    Ok(members)
}

/// The invitees official's invite sends a notify to.
fn invite_reaches(world: &World, player: Entity, def: &DungeonDef) -> bool {
    dungeon_of(world, player).is_none()
        && has_valid_avatar(world, player)
        && check_activity(world, player, def.id, &def.kind).is_ok()
}

/// Official create's dungeon checks, after the host check and before the entrance.
fn team_dungeon(world: &World, dungeon_id: DungeonId) -> Result<DungeonDef, Retcode> {
    let def =
        DungeonDef::resolve(world.resource::<GameData>(), dungeon_id).map_err(|_| Retcode::FAIL)?;
    if def.involve != Involve::SingleMultiple {
        return Err(Retcode::FAIL);
    }
    Ok(def)
}

/// Official create's checks after the entrance: a team led by the host, ready.
fn led_team(
    world: &World,
    host: Entity,
    uid: Uid,
    def: &DungeonDef,
    entry_point: Option<(SceneId, PointId)>,
) -> Result<CandidateTeam, Retcode> {
    check_activity(world, host, def.id, &def.kind)?;
    if gallery_started(world, host) {
        return Err(Retcode::ANY_GALLERY_STARTED);
    }

    let player_limit = match def.kind {
        DungeonKind::Chess | DungeonKind::WindField => 2,
        _ => 4,
    };
    let mut team = CandidateTeam {
        dungeon_id: Some(def.id),
        entry_point,
        player_limit,
        ..CandidateTeam::default()
    };
    add_member(world, &mut team, uid)?;
    team.members[0].state = MemberState::Ready;
    Ok(team)
}

/// Official `onDungeonCandidateTeamInviteReq`: the last refusal is the answer, the rest still go.
pub(crate) fn on_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamInviteReq,
) -> DungeonCandidateTeamInviteRsp {
    let mut invalid = BTreeSet::new();
    let retcode = retcode(invite(world, ctx, &req, &mut invalid));
    DungeonCandidateTeamInviteRsp {
        retcode,
        invalid_player_uids: invalid.into_iter().map(|uid| uid.0).collect(),
        ..DungeonCandidateTeamInviteRsp::default()
    }
}

/// Official lists only a refused `DUNGEON_HACHI` invitee in `invalid`.
fn invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: &DungeonCandidateTeamInviteReq,
    invalid: &mut BTreeSet<Uid>,
) -> Result<(), Retcode> {
    let team = world.resource::<CandidateTeam>();
    let Some(dungeon_id) = team.dungeon_id else {
        return Err(Retcode::FAIL);
    };
    if !is_host_in_mp(world, ctx.uid) || !is_leader(team, ctx.uid) {
        return Err(Retcode::FAIL);
    }
    if is_full(team) {
        return Err(Retcode::DUNGEON_CANDIDATE_TEAM_IS_FULL);
    }
    let def =
        DungeonDef::resolve(world.resource::<GameData>(), dungeon_id).map_err(|_| Retcode::FAIL)?;

    let now = world.resource::<WallClock>().now();
    let valid_ms = invite_valid_ms(world);
    let expires_at = UnixMillis(now.0.saturating_add_signed(valid_ms));
    let mut result = Ok(());
    for uid in req.player_uids.iter().map(|uid| Uid(*uid)) {
        let Some(invitee) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        if dungeon_of(world, invitee).is_some() {
            continue;
        }
        if !has_valid_avatar(world, invitee) {
            result = Err(Retcode::DUNGEON_BE_INVITE_PLAYER_AVATAR_ALL_DIE);
            continue;
        }
        if let Err(refused) = check_activity(world, invitee, dungeon_id, &def.kind) {
            if def.kind == DungeonKind::Other(HACHI.to_owned()) {
                invalid.insert(uid);
            }
            result = Err(refused);
            continue;
        }
        let invite = Invite {
            expires_at,
            state: InviteState::Sent,
        };
        world
            .resource_mut::<CandidateTeam>()
            .invites
            .insert(uid, invite);
        let notify = DungeonCandidateTeamInviteNotify {
            player_uid: ctx.uid.0,
            dungeon_id: dungeon_id.0,
            valid_deadline_time_sec: u32::try_from(expires_at.0 / 1000).unwrap_or(u32::MAX),
            ..DungeonCandidateTeamInviteNotify::default()
        };
        send(world, Recipient::Players(vec![uid]), notify);
    }

    if result.is_ok() {
        emit(world, CandidateTeamStarted { host: ctx.uid });
    }
    result
}

/// Official `onDungeonCandidateTeamReplyInviteReq`; an accepted member may jump to the entrance.
pub(crate) fn on_reply_invite(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamReplyInviteReq,
) -> DungeonCandidateTeamReplyInviteRsp {
    let dungeon_id = world
        .resource::<CandidateTeam>()
        .dungeon_id
        .map_or(0, |id| id.0);
    let replied = reply_invite(world, ctx, req.is_accept);

    let dest = (req.is_accept && replied.is_ok())
        .then(|| entrance_move(world, ctx.player))
        .flatten();
    let is_trans_point = dest.is_some();
    if let Some(dest) = dest {
        emit(world, InviteAcceptMove { uid: ctx.uid, dest });
    }

    DungeonCandidateTeamReplyInviteRsp {
        dungeon_id,
        retcode: retcode(replied),
        is_trans_point,
        ..DungeonCandidateTeamReplyInviteRsp::default()
    }
}

/// Official's jump: from another scene, or from beyond the const distance of the point's spot.
fn entrance_move(world: &World, player: Entity) -> Option<TransferDest> {
    let (scene_id, point_id) = world.resource::<CandidateTeam>().entry_point?;
    let data = &world.resource::<GameData>().0;
    let point = data.scene().points.get(&scene_id)?.get(point_id)?;
    let (pos, rot) = if point.tran_pos == Vec3::ZERO {
        (point.pos, point.rot)
    } else {
        (point.tran_pos, point.tran_rot)
    };

    let here = world.get::<ScenePresence>(player)?.scene_id;
    let avatar = current_avatar(world, player)?;
    let distance = world.get::<Transform>(avatar)?.pos.distance(pos);
    if here == scene_id && distance <= need_trans_distance_m(world) {
        return None;
    }

    can_transfer(world, player).ok()?;

    Some(TransferDest::Pos {
        scene_id,
        pos,
        rot: Some(rot),
    })
}

fn need_trans_distance_m(world: &World) -> f32 {
    let consts = &world.resource::<GameData>().0.item().const_values;
    let meters = consts
        .u32_at(NEED_TRANS_DISTANCE_PARAM, 0)
        .unwrap_or(DEFAULT_NEED_TRANS_DISTANCE_M);
    meters as f32
}

pub(crate) fn on_invite_accept_move(world: &mut World, moved: &InviteAcceptMove) {
    let Some(player) = world.resource::<PlayerIndex>().get(moved.uid) else {
        return;
    };

    let reason = TransferReason::DungeonInviteAccept;
    if let Err(retcode) = begin_transfer(world, player, moved.dest.clone(), reason) {
        debug!(
            "{} stays where they accepted the team invite: {retcode:?}",
            moved.uid
        );
    }
}

fn reply_invite(world: &mut World, ctx: &HandlerCtx, is_accept: bool) -> Result<(), Retcode> {
    if world.resource::<WorldOwner>().uid == ctx.uid {
        return Err(Retcode::FAIL);
    }
    let team = world.resource::<CandidateTeam>();
    if team.dungeon_id.is_none() {
        return Err(Retcode::DUNGEON_CANDIDATE_TEAM_IS_DISMISS);
    }
    let leader = team.members.first().ok_or(Retcode::FAIL)?.uid;
    let now = world.resource::<WallClock>().now();
    let pending = team
        .invites
        .get(&ctx.uid)
        .is_some_and(|invite| invite.state == InviteState::Sent);
    let live = team
        .invites
        .get(&ctx.uid)
        .is_some_and(|invite| invite.state == InviteState::Sent && now <= invite.expires_at);

    if !is_accept {
        if pending {
            set_invite(world, ctx.uid, InviteState::Refused);
            let notify = DungeonCandidateTeamRefuseNotify {
                player_uid: ctx.uid.0,
                ..DungeonCandidateTeamRefuseNotify::default()
            };
            send(world, Recipient::Players(vec![leader]), notify);
        }
        return Ok(());
    }
    if !live {
        return Err(Retcode::MP_REPLY_TIMEOUT);
    }
    if is_full(team) {
        return Err(Retcode::DUNGEON_CANDIDATE_TEAM_IS_FULL);
    }
    if !has_valid_avatar(world, ctx.player) {
        return Err(Retcode::MP_REPLY_NO_VALID_AVATAR);
    }

    set_invite(world, ctx.uid, InviteState::Accepted);
    let mut team = world.resource::<CandidateTeam>().clone();
    add_member(world, &mut team, ctx.uid)?;
    *world.resource_mut::<CandidateTeam>() = team;
    emit(world, CandidateTeamChanged);
    Ok(())
}

fn set_invite(world: &mut World, uid: Uid, state: InviteState) {
    if let Some(invite) = world.resource_mut::<CandidateTeam>().invites.get_mut(&uid) {
        invite.state = state;
    }
}

pub(crate) fn on_kick(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamKickReq,
) -> DungeonCandidateTeamKickRsp {
    let retcode = retcode(kick(world, ctx, Uid(req.player_uid)));
    DungeonCandidateTeamKickRsp {
        retcode,
        ..DungeonCandidateTeamKickRsp::default()
    }
}

fn kick(world: &mut World, ctx: &HandlerCtx, uid: Uid) -> Result<(), Retcode> {
    let team = world.resource::<CandidateTeam>();
    let allowed = team.dungeon_id.is_some()
        && is_host_in_mp(world, ctx.uid)
        && is_leader(team, ctx.uid)
        && uid != ctx.uid;
    if !allowed || world.resource::<PlayerIndex>().get(uid).is_none() {
        return Err(Retcode::FAIL);
    }
    remove_member(world, uid)?;
    emit(world, CandidateTeamChanged);
    let left = member_left(
        world,
        uid,
        DungeonCandidateTeamPlayerLeaveReason::TPLR_BE_KICK,
    );
    emit(world, left);
    Ok(())
}

pub(crate) fn on_leave(
    world: &mut World,
    ctx: &HandlerCtx,
    _: DungeonCandidateTeamLeaveReq,
) -> DungeonCandidateTeamLeaveRsp {
    let result = if world.resource::<CandidateTeam>().dungeon_id.is_none() {
        Err(Retcode::FAIL)
    } else {
        player_leave(world, ctx.uid, Leave::Normal)
    };
    DungeonCandidateTeamLeaveRsp {
        retcode: retcode(result),
        ..DungeonCandidateTeamLeaveRsp::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leave {
    Normal,
    Die,
    Disconnect,
}

/// Official `notifyPlayerLeave`, queued so it follows the seam's info notify as official sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MemberLeft {
    uid: Uid,
    reason: DungeonCandidateTeamPlayerLeaveReason,
    /// The members left and the one who went.
    to: Vec<Uid>,
}

impl Event for MemberLeft {}

/// Official `handlePlayerLeave`: the leader dismisses the team, anyone else just goes.
fn player_leave(world: &mut World, uid: Uid, leave: Leave) -> Result<(), Retcode> {
    if is_leader(world.resource::<CandidateTeam>(), uid) {
        let reason = match leave {
            Leave::Normal => DungeonCandidateTeamDismissReason::TPDR_NORMAL,
            Leave::Die => DungeonCandidateTeamDismissReason::TPDR_DIE,
            Leave::Disconnect => DungeonCandidateTeamDismissReason::TPDR_DISCONNECT,
        };
        dismiss(world, uid, reason);
        return Ok(());
    }

    remove_member(world, uid)?;
    let reason = match leave {
        Leave::Normal => DungeonCandidateTeamPlayerLeaveReason::TPLR_NORMAL,
        Leave::Die => DungeonCandidateTeamPlayerLeaveReason::TPLR_DIE,
        Leave::Disconnect => DungeonCandidateTeamPlayerLeaveReason::TPLR_DISCONNECT,
    };
    let left = member_left(world, uid, reason);
    // The 7.2 client has no leave request id, so a lone leader could never close the team.
    if let [leader] = world.resource::<CandidateTeam>().members.as_slice() {
        let leader = leader.uid;
        on_member_left(world, &left);
        dismiss(
            world,
            leader,
            DungeonCandidateTeamDismissReason::TPDR_NORMAL,
        );
        return Ok(());
    }

    emit(world, CandidateTeamChanged);
    emit(world, left);
    Ok(())
}

/// Official `notifyTeamDismiss` to every member, then `resetAll`.
fn dismiss(world: &mut World, uid: Uid, reason: DungeonCandidateTeamDismissReason) {
    let notify = DungeonCandidateTeamDismissNotify {
        reason,
        player_uid: uid.0,
        ..DungeonCandidateTeamDismissNotify::default()
    };
    let members = member_uids(world.resource::<CandidateTeam>());
    send(world, Recipient::Players(members), notify);
    *world.resource_mut::<CandidateTeam>() = CandidateTeam::default();
}

fn remove_member(world: &mut World, uid: Uid) -> Result<(), Retcode> {
    let mut team = world.resource::<CandidateTeam>().clone();
    let before = team.members.len();
    team.members.retain(|member| member.uid != uid);
    if team.members.len() == before {
        return Err(Retcode::FAIL);
    }
    refresh_slots(world, &mut team);
    *world.resource_mut::<CandidateTeam>() = team;
    Ok(())
}

fn member_left(
    world: &World,
    uid: Uid,
    reason: DungeonCandidateTeamPlayerLeaveReason,
) -> MemberLeft {
    let mut to = member_uids(world.resource::<CandidateTeam>());
    to.push(uid);
    MemberLeft { uid, reason, to }
}

pub(crate) fn on_member_left(world: &mut World, left: &MemberLeft) {
    let notify = DungeonCandidateTeamPlayerLeaveNotify {
        reason: left.reason,
        player_uid: left.uid.0,
        ..DungeonCandidateTeamPlayerLeaveNotify::default()
    };
    send(world, Recipient::Players(left.to.clone()), notify);
}

pub(crate) fn on_set_ready(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamSetReadyReq,
) -> DungeonCandidateTeamSetReadyRsp {
    let result = if req.is_ready {
        set_state(world, ctx.uid, None, MemberState::Ready)
    } else {
        set_state(world, ctx.uid, Some(MemberState::Ready), MemberState::Idle)
    };
    DungeonCandidateTeamSetReadyRsp {
        retcode: retcode(result),
        ..DungeonCandidateTeamSetReadyRsp::default()
    }
}

/// Done changing, the leader is ready again and anyone else idle.
pub(crate) fn on_set_changing_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamSetChangingAvatarReq,
) -> DungeonCandidateTeamSetChangingAvatarRsp {
    let result = if req.is_changing_avatar {
        set_state(world, ctx.uid, None, MemberState::ChangingAvatar)
    } else {
        let done = if is_leader(world.resource::<CandidateTeam>(), ctx.uid) {
            MemberState::Ready
        } else {
            MemberState::Idle
        };
        set_state(world, ctx.uid, Some(MemberState::ChangingAvatar), done)
    };
    DungeonCandidateTeamSetChangingAvatarRsp {
        retcode: retcode(result),
        ..DungeonCandidateTeamSetChangingAvatarRsp::default()
    }
}

/// Official `checkAndSetPlayerState`; `from` `None` sets whatever the state was.
fn set_state(
    world: &mut World,
    uid: Uid,
    from: Option<MemberState>,
    to: MemberState,
) -> Result<(), Retcode> {
    let mut team = world.resource_mut::<CandidateTeam>();
    if team.dungeon_id.is_none() {
        return Err(Retcode::FAIL);
    }
    let member = team
        .members
        .iter_mut()
        .find(|member| member.uid == uid)
        .ok_or(Retcode::FAIL)?;
    if from.is_some_and(|from| member.state != from) {
        return Err(Retcode::FAIL);
    }
    member.state = to;
    emit(world, CandidateTeamChanged);
    Ok(())
}

pub(crate) fn on_change_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DungeonCandidateTeamChangeAvatarReq,
) -> DungeonCandidateTeamChangeAvatarRsp {
    let guids: Vec<Guid> = req
        .avatar_guid_list
        .iter()
        .map(|guid| Guid(*guid))
        .collect();
    DungeonCandidateTeamChangeAvatarRsp {
        retcode: retcode(change_avatars(world, ctx, &guids)),
        ..DungeonCandidateTeamChangeAvatarRsp::default()
    }
}

/// Official `setPlayerAvatarVec`: one guid per slot, 0 an empty one; repeats wait for entry.
fn change_avatars(world: &mut World, ctx: &HandlerCtx, guids: &[Guid]) -> Result<(), Retcode> {
    let team = world.resource::<CandidateTeam>();
    let member = team
        .members
        .iter()
        .find(|member| member.uid == ctx.uid)
        .ok_or(Retcode::FAIL)?;
    if guids.is_empty() {
        return Err(Retcode::FAIL);
    }
    for guid in guids.iter().filter(|guid| guid.0 != 0) {
        let avatar = avatar_entity(world, *guid)
            .filter(|avatar| world.get::<ChildOf>(*avatar).map(ChildOf::parent) == Some(ctx.player))
            .ok_or(Retcode::FAIL)?;
        if !member.avatars.contains(&Some(*guid)) && !can_join(world, avatar) {
            return Err(Retcode::FAIL);
        }
    }
    if guids.len() != member.avatars.len() {
        return Err(Retcode::FAIL);
    }

    let slots = guids
        .iter()
        .map(|guid| (guid.0 != 0).then_some(*guid))
        .collect();
    let mut team = world.resource_mut::<CandidateTeam>();
    if let Some(member) = team.members.iter_mut().find(|member| member.uid == ctx.uid) {
        member.avatars = slots;
    }
    emit(world, CandidateTeamChanged);
    Ok(())
}

/// Official `onPlayerLeaveWorldScene`; leaving the world leaves the scene first.
pub(crate) fn on_left_scene(world: &mut World, left: &LeftScene) {
    let in_team = world
        .resource::<CandidateTeam>()
        .members
        .iter()
        .any(|member| member.uid == left.uid);
    let world_scene = world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .get(left.scene_id)
        .is_some_and(|row| row.scene_type == SceneType::World);
    if in_team && world_scene {
        let _ = player_leave(world, left.uid, Leave::Normal);
    }
}

/// Official `onPlayerDisconnect`, from every disconnect, held or not: the player leaves at once.
pub fn on_disconnect(world: &mut World, uid: Uid) {
    if is_member(world, uid) {
        let _ = player_leave(world, uid, Leave::Disconnect);
    }
}

/// Official `onPlayerLeaveWorld`, from whatever scene the player stands in.
pub(crate) fn on_leaving_world(world: &mut World, player: Entity) {
    let Some(uid) = world.get::<PlayerUid>(player).map(|uid| uid.0) else {
        return;
    };
    if is_member(world, uid) {
        let _ = player_leave(world, uid, Leave::Normal);
    }
}

/// Official `onPlayerCurAvatarDie`.
pub(crate) fn on_avatar_died(world: &mut World, died: &AvatarDied) {
    let in_team = world
        .resource::<CandidateTeam>()
        .members
        .iter()
        .any(|member| member.uid == died.uid);
    let current = world
        .resource::<PlayerIndex>()
        .get(died.uid)
        .and_then(|player| world.get::<ActiveTeam>(player))
        .and_then(|team| world.get::<ObjectGuid>(team.current))
        .is_some_and(|guid| guid.0 == died.avatar);
    if in_team && current {
        let _ = player_leave(world, died.uid, Leave::Die);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_proto::game::{DungeonCandidateTeamInfoNotify, PlayerEnterSceneNotify};
    use open_shen_proto::{Command, MessageKind};
    use open_shen_types::AvatarId;
    use open_shen_world_combat::{DieInfo, set_life_state};
    use open_shen_world_scene::world::set_mode;

    use super::*;
    use crate::testing::{
        BIG_WORLD, CHESS, COOP, ENTRANCE, ENTRANCE_TRAN_POS, FIGHT, GUEST, HACHI_DUNGEON, Harness,
        OWNER,
    };

    const THIRD: Uid = Uid(3);

    /// The owner and a guest whose avatars differ from the owner's, the world turned multiplayer.
    fn co_op() -> Harness {
        let mut harness = Harness::new();
        harness.add_guest();
        set_mode(&mut harness.world, WorldMode::Multi);
        let guest = harness.player(GUEST);
        let avatars = harness
            .world
            .get::<ActiveTeam>(guest)
            .unwrap()
            .avatars
            .clone();
        for avatar in avatars {
            let mut held = harness.world.get_mut::<Avatar>(avatar).unwrap();
            held.avatar_id = AvatarId(held.avatar_id.0 + 10);
        }
        harness
    }

    fn create(harness: &mut Harness, uid: Uid, dungeon: DungeonId) -> Retcode {
        let req = DungeonCandidateTeamCreateReq {
            point_id: ENTRANCE.0,
            dungeon_id: dungeon.0,
            ..DungeonCandidateTeamCreateReq::default()
        };
        let rsp: DungeonCandidateTeamCreateRsp = harness.request(uid, req);
        Retcode(rsp.retcode)
    }

    fn invite(harness: &mut Harness, uid: Uid) -> Retcode {
        let req = DungeonCandidateTeamInviteReq {
            player_uids: vec![uid.0],
            ..DungeonCandidateTeamInviteReq::default()
        };
        let rsp: DungeonCandidateTeamInviteRsp = harness.request(OWNER, req);
        Retcode(rsp.retcode)
    }

    fn reply(harness: &mut Harness, uid: Uid, is_accept: bool) -> Retcode {
        let req = DungeonCandidateTeamReplyInviteReq {
            is_accept,
            ..DungeonCandidateTeamReplyInviteReq::default()
        };
        let rsp: DungeonCandidateTeamReplyInviteRsp = harness.request(uid, req);
        Retcode(rsp.retcode)
    }

    fn ready(harness: &mut Harness, uid: Uid) {
        let req = DungeonCandidateTeamSetReadyReq {
            is_ready: true,
            ..DungeonCandidateTeamSetReadyReq::default()
        };
        let rsp: DungeonCandidateTeamSetReadyRsp = harness.request(uid, req);
        assert_eq!(rsp.retcode, 0);
    }

    /// The owner leads `dungeon` with the guest accepted and moved to the entrance, both level 20.
    fn joined(harness: &mut Harness, dungeon: DungeonId) {
        for uid in [OWNER, GUEST] {
            let player = harness.player(uid);
            harness.world.entity_mut(player).insert(PlayerLevel(20));
        }
        assert_eq!(create(harness, OWNER, dungeon), Retcode::SUCC);
        assert_eq!(invite(harness, GUEST), Retcode::SUCC);
        assert_eq!(reply(harness, GUEST, true), Retcode::SUCC);
        harness.arrive(GUEST);
    }

    fn accept(harness: &mut Harness) -> DungeonCandidateTeamReplyInviteRsp {
        let req = DungeonCandidateTeamReplyInviteReq {
            is_accept: true,
            ..DungeonCandidateTeamReplyInviteReq::default()
        };
        harness.request(GUEST, req)
    }

    fn sent_kinds(harness: &mut Harness) -> Vec<MessageKind> {
        let outbox = harness.world.resource_mut::<Outbox>().take();
        outbox
            .into_iter()
            .map(|entry| entry.packet.kind())
            .collect()
    }

    fn team(harness: &Harness) -> &CandidateTeam {
        harness.world.resource::<CandidateTeam>()
    }

    fn enter_check(harness: &Harness, dungeon: DungeonId) -> Result<Option<Vec<Entity>>, Retcode> {
        team_players(&harness.world, harness.player(OWNER), dungeon)
    }

    fn checks(harness: &mut Harness) -> Mut<'_, CandidateChecks> {
        harness.world.resource_mut::<CandidateChecks>()
    }

    fn running_in_the_owners_scene(world: &World, scene: Entity) -> bool {
        let owner = world.resource::<PlayerIndex>().get(OWNER).unwrap();
        world
            .get::<ScenePresence>(owner)
            .map(|presence| presence.scene)
            == Some(scene)
    }

    fn refuse_everyone(_: &World, _: Entity, _: DungeonId) -> Result<(), Retcode> {
        Err(Retcode::ACTIVITY_CLOSE)
    }

    fn refuse_the_guest(world: &World, player: Entity, _: DungeonId) -> Result<(), Retcode> {
        match world.get::<PlayerUid>(player) {
            Some(uid) if uid.0 == GUEST => Err(Retcode::ACTIVITY_CLOSE),
            _ => Ok(()),
        }
    }

    fn invite_rsp(harness: &mut Harness, uid: Uid) -> DungeonCandidateTeamInviteRsp {
        let req = DungeonCandidateTeamInviteReq {
            player_uids: vec![uid.0],
            ..DungeonCandidateTeamInviteReq::default()
        };
        harness.request(OWNER, req)
    }

    #[test]
    fn two_players_get_two_slots_each() {
        assert_eq!((slot_count(2, true), slot_count(2, false)), (2, 2));
    }

    #[test]
    fn three_players_give_the_leader_two_slots() {
        assert_eq!((slot_count(3, true), slot_count(3, false)), (2, 1));
    }

    #[test]
    fn only_the_host_in_mp_can_create_a_team() {
        let mut alone = Harness::new();
        let mut harness = co_op();

        let single = create(&mut alone, OWNER, COOP);
        let guest = create(&mut harness, GUEST, COOP);
        let host = create(&mut harness, OWNER, COOP);

        assert_eq!(
            (single, guest, host),
            (Retcode::FAIL, Retcode::FAIL, Retcode::SUCC)
        );
        let team = team(&harness);
        assert_eq!((team.dungeon_id, team.player_limit), (Some(COOP), 4));
        assert_eq!(team.members.len(), 1);
        assert_eq!(team.members[0].state, MemberState::Ready);
        let picked = team.members[0].avatars.iter().flatten().count();
        assert_eq!((team.members[0].avatars.len(), picked), (4, 2));
    }

    #[test]
    fn a_host_left_alone_in_a_multiplayer_world_still_creates_a_team() {
        let mut harness = co_op();
        let guest = harness.player(GUEST);
        harness.world.despawn(guest);

        let host = create(&mut harness, OWNER, COOP);

        assert_eq!(host, Retcode::SUCC);
    }

    #[test]
    fn a_host_whose_world_is_not_multiplayer_yet_creates_no_team() {
        let mut harness = co_op();
        set_mode(&mut harness.world, WorldMode::Single);

        let host = create(&mut harness, OWNER, COOP);

        assert_eq!(host, Retcode::FAIL);
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn a_host_whose_only_guest_is_held_still_creates_a_team() {
        let mut harness = co_op();
        let held = harness.player(GUEST);
        harness.world.entity_mut(held).insert(Disconnected);

        let host = create(&mut harness, OWNER, COOP);

        assert_eq!(host, Retcode::SUCC);
    }

    #[test]
    fn a_chess_dungeon_limits_the_team_to_two() {
        let mut harness = co_op();

        create(&mut harness, OWNER, CHESS);

        assert_eq!(team(&harness).player_limit, 2);
    }

    #[test]
    fn an_invite_to_a_full_team_is_refused() {
        let mut harness = co_op();
        joined(&mut harness, CHESS);

        let again = invite(&mut harness, GUEST);

        assert_eq!(again, Retcode::DUNGEON_CANDIDATE_TEAM_IS_FULL);
        let slots: Vec<usize> = team(&harness)
            .members
            .iter()
            .map(|member| member.avatars.len())
            .collect();
        assert_eq!(slots, [2, 2]);
    }

    #[test]
    fn an_expired_invite_reply_is_a_timeout() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);
        invite(&mut harness, GUEST);

        harness.advance(Duration::from_secs(11));
        let late = reply(&mut harness, GUEST, true);

        assert_eq!(late, Retcode::MP_REPLY_TIMEOUT);
        assert_eq!(team(&harness).members.len(), 1);
    }

    #[test]
    fn the_leader_leaving_dismisses_the_team() {
        let mut harness = co_op();
        joined(&mut harness, COOP);

        let rsp: DungeonCandidateTeamLeaveRsp =
            harness.request(OWNER, DungeonCandidateTeamLeaveReq::default());

        assert_eq!(rsp.retcode, 0);
        assert_eq!(team(&harness).dungeon_id, None);
        let sent = harness.sent::<DungeonCandidateTeamDismissNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0, Recipient::Players(vec![OWNER, GUEST]));
    }

    #[test]
    fn entering_needs_every_member_ready() {
        let mut harness = co_op();
        joined(&mut harness, COOP);

        let refused = enter_check(&harness, COOP);

        assert_eq!(refused, Err(Retcode::DUNGEON_CANDIDATE_TEAM_NOT_ALL_READY));
    }

    #[test]
    fn an_avatar_chosen_twice_blocks_entry() {
        let mut harness = Harness::new();
        harness.add_guest();
        set_mode(&mut harness.world, WorldMode::Multi);
        joined(&mut harness, COOP);
        ready(&mut harness, GUEST);

        let refused = enter_check(&harness, COOP);

        assert_eq!(
            refused,
            Err(Retcode::DUNGEON_CANDIDATE_TEAM_HAS_REPEAT_AVATAR)
        );
    }

    #[test]
    fn a_member_below_the_level_limit_blocks_entry() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        ready(&mut harness, GUEST);
        let guest = harness.player(GUEST);
        harness.world.entity_mut(guest).insert(PlayerLevel(5));

        let refused = enter_check(&harness, COOP);

        assert_eq!(
            refused,
            Err(Retcode::DUNGEON_CANDIDATE_TEAM_SOMEONE_LEVEL_LIMIT)
        );
    }

    #[test]
    fn entering_takes_every_member_leader_first() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        ready(&mut harness, GUEST);

        let players = enter_check(&harness, COOP);
        disband_entered(&mut harness.world);

        let expected = vec![harness.player(OWNER), harness.player(GUEST)];
        assert_eq!(players, Ok(Some(expected)));
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn a_member_gone_from_the_world_is_left_out_of_the_entry() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        ready(&mut harness, GUEST);
        let gone = CandidateMember {
            uid: Uid(9),
            avatars: Vec::new(),
            state: MemberState::Idle,
        };
        harness
            .world
            .resource_mut::<CandidateTeam>()
            .members
            .push(gone);

        let players = enter_check(&harness, COOP);

        let expected = vec![harness.player(OWNER), harness.player(GUEST)];
        assert_eq!(players, Ok(Some(expected)));
    }

    #[test]
    fn the_leader_entering_another_dungeon_leaves_the_team_behind() {
        let mut harness = co_op();
        joined(&mut harness, COOP);

        let check = enter_check(&harness, CHESS);
        harness.enter(OWNER, CHESS);

        assert_eq!(check, Ok(None));
        assert_eq!(team(&harness).dungeon_id, None);
        let sent = harness.sent::<DungeonCandidateTeamDismissNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].1.reason,
            DungeonCandidateTeamDismissReason::TPDR_NORMAL
        );
    }

    #[test]
    fn a_member_leaving_the_lone_leader_behind_dismisses_the_team() {
        let mut harness = co_op();
        joined(&mut harness, COOP);

        on_disconnect(&mut harness.world, GUEST);
        harness.settle();

        assert_eq!(team(&harness).dungeon_id, None);
        let left = harness.sent::<DungeonCandidateTeamPlayerLeaveNotify>();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, Recipient::Players(vec![OWNER, GUEST]));
        assert_eq!(
            left[0].1.reason,
            DungeonCandidateTeamPlayerLeaveReason::TPLR_DISCONNECT
        );
        let dismissed = harness.sent::<DungeonCandidateTeamDismissNotify>();
        assert_eq!(dismissed.len(), 1);
        assert_eq!(dismissed[0].0, Recipient::Players(vec![OWNER]));
    }

    #[test]
    fn a_disconnected_leader_dismisses_the_team_as_a_disconnect() {
        let mut harness = co_op();
        joined(&mut harness, COOP);

        on_disconnect(&mut harness.world, OWNER);

        let sent = harness.sent::<DungeonCandidateTeamDismissNotify>();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].1.reason,
            DungeonCandidateTeamDismissReason::TPDR_DISCONNECT
        );
    }

    #[test]
    fn a_member_leaving_the_world_from_a_pair_dismisses_the_team() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        let guest = harness.player(GUEST);

        on_leaving_world(&mut harness.world, guest);
        harness.settle();

        assert_eq!(team(&harness).dungeon_id, None);
        let left = harness.sent::<DungeonCandidateTeamPlayerLeaveNotify>();
        assert_eq!(left.len(), 1);
        assert_eq!(
            left[0].1.reason,
            DungeonCandidateTeamPlayerLeaveReason::TPLR_NORMAL
        );
        assert_eq!(harness.sent::<DungeonCandidateTeamDismissNotify>().len(), 1);
    }

    #[test]
    fn a_member_leaving_the_world_leaves_a_team_of_three_standing() {
        let mut harness = co_op();
        harness.add_guest_as(THIRD);
        joined(&mut harness, COOP);
        let third = harness.player(THIRD);
        harness.world.entity_mut(third).insert(PlayerLevel(20));
        assert_eq!(invite(&mut harness, THIRD), Retcode::SUCC);
        assert_eq!(reply(&mut harness, THIRD, true), Retcode::SUCC);
        harness.world.resource_mut::<Outbox>().take();
        let guest = harness.player(GUEST);

        on_leaving_world(&mut harness.world, guest);
        harness.settle();

        let team = team(&harness);
        let members: Vec<Uid> = team.members.iter().map(|member| member.uid).collect();
        assert_eq!(members, [OWNER, THIRD]);
        assert_eq!(team.dungeon_id, Some(COOP));
        let kinds: Vec<_> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|entry| entry.packet.kind())
            .collect();
        let info = kinds
            .iter()
            .position(|kind| *kind == DungeonCandidateTeamInfoNotify::KIND);
        let leave = kinds
            .iter()
            .position(|kind| *kind == DungeonCandidateTeamPlayerLeaveNotify::KIND);
        assert!(matches!((info, leave), (Some(info), Some(leave)) if info < leave));
        assert!(!kinds.contains(&DungeonCandidateTeamDismissNotify::KIND));
    }

    #[test]
    fn a_kick_sends_the_team_info_before_the_leave_notify() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        harness.world.resource_mut::<Outbox>().take();

        let req = DungeonCandidateTeamKickReq {
            player_uid: GUEST.0,
            ..DungeonCandidateTeamKickReq::default()
        };
        let rsp: DungeonCandidateTeamKickRsp = harness.request(OWNER, req);

        assert_eq!(rsp.retcode, 0);
        let kinds: Vec<_> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .map(|entry| entry.packet.kind())
            .collect();
        let info = kinds
            .iter()
            .position(|kind| *kind == DungeonCandidateTeamInfoNotify::KIND);
        let leave = kinds
            .iter()
            .position(|kind| *kind == DungeonCandidateTeamPlayerLeaveNotify::KIND);
        assert!(matches!((info, leave), (Some(info), Some(leave)) if info < leave));
    }

    #[test]
    fn accepting_away_from_the_entrance_moves_the_guest_there_after_the_team_info() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);
        invite(&mut harness, GUEST);
        harness.world.resource_mut::<Outbox>().take();

        let rsp = accept(&mut harness);

        assert_eq!((rsp.retcode, rsp.is_trans_point), (0, true));
        let entering = harness
            .entering(GUEST)
            .expect("the guest moves to the entrance");
        assert_eq!(entering.reason, TransferReason::DungeonInviteAccept);
        let dest = (entering.dest.scene_id, entering.dest.pos);
        assert_eq!(dest, (BIG_WORLD, ENTRANCE_TRAN_POS));
        let kinds = sent_kinds(&mut harness);
        let info = kinds
            .iter()
            .position(|kind| *kind == DungeonCandidateTeamInfoNotify::KIND);
        let moved = kinds
            .iter()
            .position(|kind| *kind == PlayerEnterSceneNotify::KIND);
        assert!(matches!((info, moved), (Some(info), Some(moved)) if info < moved));
    }

    #[test]
    fn accepting_within_the_distance_of_the_entrance_moves_nobody() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);
        invite(&mut harness, GUEST);
        let guest = harness.player(GUEST);
        let avatar = current_avatar(&harness.world, guest).unwrap();
        let beside = Vec3::new(ENTRANCE_TRAN_POS.x, 0.0, ENTRANCE_TRAN_POS.z + 9.0);
        harness.world.get_mut::<Transform>(avatar).unwrap().pos = beside;

        let rsp = accept(&mut harness);

        assert_eq!((rsp.retcode, rsp.is_trans_point), (0, false));
        assert_eq!(harness.entering(GUEST), None);
        assert_eq!(team(&harness).members.len(), 2);
    }

    #[test]
    fn chosen_avatars_keep_each_members_filled_slots_that_still_exist() {
        let mut harness = co_op();
        joined(&mut harness, COOP);
        let ice = Guid::new(OWNER, 2);
        let mut team = harness.world.resource_mut::<CandidateTeam>();
        team.members[0].avatars = vec![None, Some(ice)];
        team.members[1].avatars = vec![Some(Guid::new(GUEST, 9)), None];

        let chosen = chosen_avatars(&harness.world);

        assert_eq!(chosen, BTreeMap::from([(OWNER, vec![ice])]));
    }

    #[test]
    fn a_running_gallery_in_the_scene_refuses_the_create() {
        let mut harness = co_op();
        checks(&mut harness)
            .gallery_started
            .push(running_in_the_owners_scene);

        let refused = create(&mut harness, OWNER, COOP);

        assert_eq!(refused, Retcode::ANY_GALLERY_STARTED);
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn an_activity_kind_create_answers_the_activity_refusal() {
        let mut harness = co_op();
        checks(&mut harness).activity.push(refuse_everyone);

        let refused = create(&mut harness, OWNER, CHESS);

        assert_eq!(refused, Retcode::ACTIVITY_CLOSE);
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn a_dungeon_of_no_activity_kind_skips_the_activity_check() {
        let mut harness = co_op();
        checks(&mut harness).activity.push(refuse_everyone);

        assert_eq!(create(&mut harness, OWNER, COOP), Retcode::SUCC);
    }

    #[test]
    fn an_invitee_refused_by_the_activity_check_gets_no_invite() {
        let mut harness = co_op();
        checks(&mut harness).activity.push(refuse_the_guest);
        assert_eq!(create(&mut harness, OWNER, CHESS), Retcode::SUCC);

        let rsp = invite_rsp(&mut harness, GUEST);

        assert_eq!(Retcode(rsp.retcode), Retcode::ACTIVITY_CLOSE);
        assert!(rsp.invalid_player_uids.is_empty());
        assert!(team(&harness).invites.is_empty());
        assert!(
            harness
                .sent::<DungeonCandidateTeamInviteNotify>()
                .is_empty()
        );
        assert!(harness.events::<CandidateTeamStarted>().is_empty());
    }

    #[test]
    fn a_refused_hachi_invitee_is_listed_invalid() {
        let mut harness = co_op();
        checks(&mut harness).activity.push(refuse_the_guest);
        assert_eq!(create(&mut harness, OWNER, HACHI_DUNGEON), Retcode::SUCC);

        let rsp = invite_rsp(&mut harness, GUEST);

        assert_eq!(Retcode(rsp.retcode), Retcode::ACTIVITY_CLOSE);
        assert_eq!(rsp.invalid_player_uids, [GUEST.0]);
    }

    #[test]
    fn the_invite_notify_carries_its_deadline_in_unix_seconds() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);
        let now = harness.world.resource::<WallClock>().now();

        invite(&mut harness, GUEST);

        let notifies = harness.sent::<DungeonCandidateTeamInviteNotify>();
        let deadline = u64::from(notifies[0].1.valid_deadline_time_sec);
        assert_eq!(deadline, now.0 / 1000 + 10);
    }

    #[test]
    fn a_successful_invite_emits_candidate_team_started() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);

        invite(&mut harness, GUEST);

        let host = CandidateTeamStarted { host: OWNER };
        assert_eq!(harness.events::<CandidateTeamStarted>(), [host]);
        assert_eq!(harness.sent::<DungeonCandidateTeamInviteNotify>().len(), 1);
    }

    #[test]
    fn a_refused_invite_emits_no_candidate_team_started() {
        let mut harness = co_op();
        create(&mut harness, OWNER, COOP);
        let guest = harness.player(GUEST);
        let avatars = harness
            .world
            .get::<ActiveTeam>(guest)
            .unwrap()
            .avatars
            .clone();
        for avatar in avatars {
            set_life_state(
                &mut harness.world,
                avatar,
                LifeState::Dead,
                DieInfo::default(),
            )
            .unwrap();
        }
        harness.settle();

        let refused = invite(&mut harness, GUEST);

        assert_eq!(refused, Retcode::DUNGEON_BE_INVITE_PLAYER_AVATAR_ALL_DIE);
        assert!(harness.events::<CandidateTeamStarted>().is_empty());
        assert!(team(&harness).invites.is_empty());
    }

    fn form(harness: &mut Harness, uid: Uid, dungeon: DungeonId) -> Result<usize, Retcode> {
        let player = harness.player(uid);
        form_by_gm(&mut harness.world, player, dungeon)
    }

    #[test]
    fn a_gm_team_takes_every_world_player_ready_and_enters_whole() {
        let mut harness = co_op();
        for uid in [OWNER, GUEST] {
            let player = harness.player(uid);
            harness.world.entity_mut(player).insert(PlayerLevel(20));
        }

        let formed = form(&mut harness, OWNER, COOP);

        assert_eq!(formed, Ok(2));
        let team = team(&harness);
        assert_eq!((team.dungeon_id, team.entry_point), (Some(COOP), None));
        let states: Vec<(Uid, MemberState)> = team
            .members
            .iter()
            .map(|member| (member.uid, member.state))
            .collect();
        assert_eq!(
            states,
            [(OWNER, MemberState::Ready), (GUEST, MemberState::Ready)]
        );
        let expected = vec![harness.player(OWNER), harness.player(GUEST)];
        assert_eq!(enter_check(&harness, COOP), Ok(Some(expected)));
        assert!(
            harness
                .sent::<DungeonCandidateTeamInviteNotify>()
                .is_empty()
        );
    }

    #[test]
    fn a_gm_team_is_refused_alone_to_a_guest_and_for_a_single_player_dungeon() {
        let mut alone = Harness::new();
        let mut harness = co_op();

        let single = form(&mut alone, OWNER, COOP);
        let guest = form(&mut harness, GUEST, COOP);
        let single_player_dungeon = form(&mut harness, OWNER, FIGHT);

        assert_eq!(
            (single, guest, single_player_dungeon),
            (Err(Retcode::FAIL), Err(Retcode::FAIL), Err(Retcode::FAIL))
        );
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn a_gm_team_leaves_out_a_player_the_activity_check_refuses() {
        let mut harness = co_op();
        checks(&mut harness).activity.push(refuse_the_guest);

        let formed = form(&mut harness, OWNER, CHESS);

        assert_eq!(formed, Ok(1));
        let uids: Vec<Uid> = team(&harness).members.iter().map(|m| m.uid).collect();
        assert_eq!(uids, [OWNER]);
    }

    #[test]
    fn a_gm_team_sends_the_team_info_once_as_create_does() {
        let mut harness = co_op();

        let formed = form(&mut harness, OWNER, CHESS);
        harness.settle();

        assert_eq!(formed, Ok(2));
        assert_eq!(harness.sent::<DungeonCandidateTeamInfoNotify>().len(), 1);
    }

    #[test]
    fn a_gm_team_leaves_out_a_held_guest() {
        let mut harness = co_op();
        harness.add_guest_as(THIRD);
        for uid in [OWNER, GUEST, THIRD] {
            let player = harness.player(uid);
            harness.world.entity_mut(player).insert(PlayerLevel(20));
        }
        let held = harness.player(GUEST);
        harness.world.entity_mut(held).insert(Disconnected);

        let formed = form(&mut harness, OWNER, COOP);

        assert_eq!(formed, Ok(2));
        let uids: Vec<Uid> = team(&harness).members.iter().map(|m| m.uid).collect();
        assert_eq!(uids, [OWNER, THIRD]);
    }

    #[test]
    fn a_host_whose_only_guest_is_held_forms_no_gm_team() {
        let mut harness = co_op();
        let held = harness.player(GUEST);
        harness.world.entity_mut(held).insert(Disconnected);

        let formed = form(&mut harness, OWNER, CHESS);

        assert_eq!(formed, Err(Retcode::FAIL));
        assert_eq!(team(&harness).dungeon_id, None);
    }

    #[test]
    fn a_gm_team_leaves_out_a_guest_below_the_level_limit() {
        let mut harness = co_op();
        let (owner, guest) = (harness.player(OWNER), harness.player(GUEST));
        harness.world.entity_mut(owner).insert(PlayerLevel(20));
        harness.world.entity_mut(guest).insert(PlayerLevel(5));

        let formed = form(&mut harness, OWNER, COOP);

        assert_eq!(formed, Ok(1));
        assert_eq!(enter_check(&harness, COOP), Ok(Some(vec![owner])));
    }
}
