//! With world-play and feature-activity, official `startHideAndSeekByGm` and the play's end.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityId;
use open_shen_feature_activity::hide_and_seek::{
    choose_hunter, count_away, count_identity, disappear_rule, end_play, hider_count,
    next_play_index, opening_hide_and_seek, set_in_play, state,
};
use open_shen_feature_match::punish::{HideAndSeekMatch, force_quit};
use open_shen_feature_match::request::{ActivityMatch, ActivityMatchResult};
use open_shen_player_core::avatar::by_id;
use open_shen_player_core::scene_progress::is_area_unlocked;
use open_shen_player_core::team::{MpTeam, restore_mp_team, set_mp_team};
use open_shen_player_quest::api::is_quest_finished;
use open_shen_proto::game::{
    HideAndSeekSelectAvatarReq, HideAndSeekSelectSkillReq, HideAndSeekSelectSkillRsp,
    HideAndSeekSetReadyReq,
};
use open_shen_resources::MatchLimit;
use open_shen_types::{AvatarId, QuestId, Retcode, Uid};
use open_shen_world_play::multistage::hide_and_seek::{
    self, HideAndSeekPlay, HideAndSeekStart, LeaveWorldReason,
};
use open_shen_world_play::{
    Disappearance, HideAndSeekDisappeared, HideAndSeekEnded, HideAndSeekEntered,
};
use open_shen_world_scene::enter::{ScenePresence, TransferReason};
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::scene_entity;
use tracing::warn;

use crate::coop::{Dissolving, Target};
use crate::save::LeaveReason;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        world.insert_resource(HideAndSeekMatch(running_match));
    });
    r.on_event(on_disappeared);
    r.on_event(on_ended);
    r.on_event(on_entered);
    r.on_notify(select_avatar);
    r.on_notify(set_ready);
    r.on_request(select_skill);
}

/// Official `MATCH_SUB_TYPE_HIDE`, the general match sub type that starts a play.
pub(crate) const HIDE_MATCH_SUB_TYPE: &str = "MATCH_SUB_TYPE_HIDE";

/// The co-op team a player's first avatar pick of a play replaced.
#[derive(Component)]
struct TeamBeforePick(Option<MpTeam>);

/// Official `startHideAndSeekByGm` and `initHideAndSeekPlay`; answers the new play index.
pub(crate) fn start_hide_and_seek(
    world: &mut World,
    player: Entity,
    map_id: u32,
) -> Result<u32, Retcode> {
    let (activity, start) = check_start(world, player, map_id)?;
    init_play(world, player, activity, start)
}

/// Official `startHideAndSeekByMatch`: `team` is the match's players and hider counts, host first.
pub(crate) fn start_hide_and_seek_by_match(
    world: &mut World,
    player: Entity,
    match_id: u32,
    map_id: u32,
    team: &[(Uid, u32)],
) -> Result<u32, Retcode> {
    let (activity, start) = check_match_start(world, player, match_id, map_id, team)?;
    init_play(world, player, activity, start)
}

/// The world's players as a match's team, the owner first, each with its hider count.
pub(crate) fn world_team(world: &World) -> Vec<(Uid, u32)> {
    let owner = world.resource::<WorldOwner>().uid;
    let mut team: Vec<(Uid, u32)> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, player)| (uid, hider_count(world, player)))
        .collect();
    team.sort_by_key(|(uid, _)| (*uid != owner, *uid));

    team
}

/// Official `initHideAndSeekPlay` from its counter on.
fn init_play(
    world: &mut World,
    player: Entity,
    activity: ActivityId,
    start: HideAndSeekStart,
) -> Result<u32, Retcode> {
    let map_id = start.map_id;
    let play_index = next_play_index(world, player, activity)?;
    if let Err(error) = hide_and_seek::start(world, play_index, start) {
        warn!("hide and seek play {play_index} on map {map_id} refused: {error}");
        return Err(Retcode::FAIL);
    }

    set_in_play(world, player, activity, map_id);

    Ok(play_index)
}

/// Official `startHideAndSeekByMatch`'s checks, then `initHideAndSeekPlay`'s on the team.
fn check_match_start(
    world: &World,
    player: Entity,
    match_id: u32,
    map_id: u32,
    team: &[(Uid, u32)],
) -> Result<(ActivityId, HideAndSeekStart), Retcode> {
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    if world.resource::<WorldOwner>().uid != uid {
        return Err(Retcode::MP_NOT_IN_MY_WORLD);
    }
    if !map_conds_hold(world, player, map_id, UnlockScene::Map) {
        return Err(Retcode::HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN);
    }
    let hunter = match_hunter(team).ok_or(Retcode::FAIL)?;
    let players: BTreeSet<Uid> = team.iter().map(|(uid, _)| *uid).collect();
    let activity = check_init(world, player, map_id, &players)?;

    let start = HideAndSeekStart {
        map_id,
        activity_id: activity.0,
        owner: uid,
        hunter,
        players,
        match_id,
    };

    Ok((activity, start))
}

/// Official `startHideAndSeekByMatch`'s pick: the first with the most plays as a hider.
fn match_hunter(team: &[(Uid, u32)]) -> Option<Uid> {
    let mut hunter: Option<(Uid, u32)> = None;
    for &(uid, count) in team {
        if hunter.is_none_or(|(_, most)| count > most) {
            hunter = Some((uid, count));
        }
    }

    hunter.map(|(uid, _)| uid)
}

/// The scene a map unlock cond reads its area in.
#[derive(Clone, Copy)]
enum UnlockScene {
    /// Official `getMapMatchLimitIndexVec`, at the matched start.
    Map,
    /// Official `isMeetMatchCond`, at the match start.
    Current,
}

/// Every cond of the map holds, an unknown type never; an unknown map is limited.
fn map_conds_hold(world: &World, player: Entity, map_id: u32, unlock: UnlockScene) -> bool {
    let data = world.resource::<GameData>().0.clone();
    let Some(map) = data.activity().hide_and_seek.maps.get(map_id) else {
        return false;
    };
    let scene = match unlock {
        UnlockScene::Map => Some(map.scene_id),
        UnlockScene::Current => world.get::<ScenePresence>(player).map(|held| held.scene_id),
    };
    map.cond.iter().all(|cond| match cond.limit {
        MatchLimit::None => true,
        MatchLimit::MapUnlock => {
            scene.is_some_and(|scene| is_area_unlocked(world, player, scene, cond.param))
        }
        MatchLimit::QuestFinish => is_quest_finished(world, player, QuestId(cond.param)),
        MatchLimit::Unknown => false,
    })
}

/// Official `checkGeneralMatch`'s hide and seek case and the unit's `getMeetMatchLimit`.
pub(super) fn check_general_match(
    world: &World,
    player: Entity,
    params: &[u32],
) -> ActivityMatchResult {
    let activity = opening_hide_and_seek(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    if !params.is_empty() {
        return Err(Retcode::FAIL);
    }

    // The row's limit list is server-only; 5111's map list is the 3.4 list of match 1001 (079).
    let data = world.resource::<GameData>().0.clone();
    let tables = &data.activity().hide_and_seek;
    let maps = tables
        .basic_of_activity(activity.0)
        .map(|basic| basic.map_list.clone())
        .unwrap_or_default();
    let met = maps
        .into_iter()
        .filter(|map| map_conds_hold(world, player, *map, UnlockScene::Current))
        .collect();

    Ok(ActivityMatch {
        params: met,
        limited: true,
    })
}

/// Official `findCurrentHideAndSeekPlay`: the play `player`'s activity is running.
pub(crate) fn running_play(world: &World, player: Entity) -> Option<Entity> {
    let activity = opening_hide_and_seek(world, player)?;
    let held = state(world, player, activity);
    if !held.in_play {
        return None;
    }
    let data = world.resource::<GameData>().0.clone();
    let map = data.activity().hide_and_seek.maps.get(held.cur_map_id)?;
    let scene = scene_entity(world, map.scene_id)?;
    hide_and_seek::find(world, scene, map.group_id, held.play_index)
}

/// Official reads the play of the player's scene owner, here the world's owner.
fn running_match(world: &World, _: Entity) -> u32 {
    let owner = world.resource::<WorldOwner>().uid;
    let owner = world.resource::<PlayerIndex>().get(owner);
    let play = owner.and_then(|owner| running_play(world, owner));
    let play = play.and_then(|play| world.get::<HideAndSeekPlay>(play));
    play.map_or(0, |play| play.match_id)
}

/// Official `onPlayerLeaveWorld`'s ban; the game calls it before the save and a host's dissolve.
pub(crate) fn punish_leaver(world: &mut World, uid: Uid, reason: LeaveReason) {
    let host = world.get_resource::<Dissolving>().map(|held| held.0);
    let Some(reason) = leave_world_reason(uid, reason, host) else {
        return;
    };
    let Some((target, match_id)) = hide_and_seek::quit_punish(world, uid, reason) else {
        return;
    };
    let Some(player) = world.resource::<PlayerIndex>().get(target) else {
        return;
    };

    force_quit(world, player, match_id);
}

/// Official `getLeaveWorldReason`; `host` is the host's reason while its dissolve sends `uid` home.
fn leave_world_reason(
    uid: Uid,
    reason: LeaveReason,
    host: Option<LeaveReason>,
) -> Option<LeaveWorldReason> {
    if reason.forgives_quit() || host.is_some_and(LeaveReason::forgives_quit) {
        return None;
    }
    // Official `kickAllPlayerOnOwnerLeave` takes each guest out with no destination.
    if host.is_some() {
        return Some(LeaveWorldReason::Logout);
    }

    match reason {
        LeaveReason::Transfer(Target::Own(back)) => match back.reason {
            TransferReason::TeamKick => Some(LeaveWorldReason::KickByOwner),
            TransferReason::TeamBack => Some(LeaveWorldReason::BackMyWorld),
            _ => None,
        },
        // Official `backMyWorld` enters the own world as `TEAM_BACK`.
        LeaveReason::Transfer(Target::Player(target)) if target == uid => {
            Some(LeaveWorldReason::BackMyWorld)
        }
        LeaveReason::Transfer(_) => None,
        LeaveReason::Logout
        | LeaveReason::GraceExpired
        | LeaveReason::Disconnect(_)
        | LeaveReason::Kick(_) => Some(LeaveWorldReason::Logout),
        LeaveReason::Shutdown | LeaveReason::ForeignWrite => None,
    }
}

/// Official handler routing: a guest's request goes through the world owner's activity.
fn activity_holder(world: &World, player: Entity) -> Option<Entity> {
    opening_hide_and_seek(world, player)?;
    let owner = world
        .resource::<PlayerIndex>()
        .get(world.resource::<WorldOwner>().uid)?;
    if owner == player {
        return Some(owner);
    }

    let scene = |player| world.get::<ScenePresence>(player).map(|held| held.scene);
    let shared = scene(player).is_some() && scene(player) == scene(owner);
    shared.then_some(owner)
}

/// The running play a request of `player` reaches.
fn current_play(world: &World, player: Entity) -> Option<Entity> {
    activity_holder(world, player).and_then(|holder| running_play(world, holder))
}

/// Official `onHideAndSeekSelectSkillReq`, on the play: the 7.2 ids live in its battle info.
fn select_skill(
    world: &mut World,
    ctx: &HandlerCtx,
    req: HideAndSeekSelectSkillReq,
) -> HideAndSeekSelectSkillRsp {
    let picked = match current_play(world, ctx.player) {
        Some(play) => hide_and_seek::select_skills(world, play, ctx.uid, &req.skill_list)
            .map_err(|error| error.to_string()),
        None => Err("no running play".to_owned()),
    };
    match picked {
        Ok(skill_list) => HideAndSeekSelectSkillRsp {
            skill_list,
            ..HideAndSeekSelectSkillRsp::default()
        },
        Err(reason) => {
            warn!(
                "hide and seek skills {:?} of {} refused: {reason}",
                req.skill_list, ctx.uid
            );
            HideAndSeekSelectSkillRsp {
                retcode: Retcode::FAIL.0,
                ..HideAndSeekSelectSkillRsp::default()
            }
        }
    }
}

/// Official `selectHideAndSeekAvatar`; its reply has no 7.2 command id, so a refusal is logged.
fn select_avatar(world: &mut World, ctx: &HandlerCtx, req: HideAndSeekSelectAvatarReq) {
    if let Err(code) = pick_avatar(world, ctx, req.avatar_id) {
        warn!(
            "hide and seek avatar {} of {} refused: {code:?}",
            req.avatar_id, ctx.uid
        );
    }
}

/// Official `onSelectHideAndSeekAvatar`: the picked formal avatar becomes the one on the field.
fn pick_avatar(world: &mut World, ctx: &HandlerCtx, avatar_id: u32) -> Result<(), Retcode> {
    let play = current_play(world, ctx.player).ok_or(Retcode::FAIL)?;
    if !hide_and_seek::picking(world, play) {
        return Err(Retcode::FAIL);
    }
    let avatar = by_id(world, ctx.player, AvatarId(avatar_id)).ok_or(Retcode::FAIL)?;
    let guid = world.get::<ObjectGuid>(avatar).ok_or(Retcode::FAIL)?.0;
    let costume_id = world
        .get::<AvatarSceneInfo>(avatar)
        .map_or(0, |shown| shown.0.costume_id);

    let dead = super::team::dead_avatars(world);
    let before = world.get::<MpTeam>(ctx.player).cloned();
    let fielded = set_mp_team(world, ctx.player, &[guid], guid, 1, |avatar| {
        !dead.contains(&avatar)
    });
    fielded.map_err(|code| Retcode(code.0))?;
    if world.get::<TeamBeforePick>(ctx.player).is_none() {
        world.entity_mut(ctx.player).insert(TeamBeforePick(before));
    }
    hide_and_seek::set_avatar(world, play, ctx.uid, avatar_id, costume_id);

    Ok(())
}

/// Official `setHideAndSeekReady`; its reply has no 7.2 command id, so a refusal is logged.
fn set_ready(world: &mut World, ctx: &HandlerCtx, _req: HideAndSeekSetReadyReq) {
    let Some(play) = current_play(world, ctx.player) else {
        warn!("hide and seek ready of {} outside a play", ctx.uid);
        return;
    };
    if let Err(error) = hide_and_seek::set_ready(world, play, ctx.uid) {
        warn!("hide and seek ready of {} refused: {error}", ctx.uid);
    }
}

/// Official's checks on every world player; the hunter is their `choose_hunter`.
fn check_start(
    world: &World,
    player: Entity,
    map_id: u32,
) -> Result<(ActivityId, HideAndSeekStart), Retcode> {
    let players: BTreeSet<Uid> = world
        .resource::<PlayerIndex>()
        .iter()
        .map(|(uid, _)| uid)
        .collect();
    let activity = check_init(world, player, map_id, &players)?;
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;

    let start = HideAndSeekStart {
        map_id,
        activity_id: activity.0,
        owner: uid,
        hunter: hunter_of(world, &players).expect("two players at least"),
        players,
        match_id: 0,
    };

    Ok((activity, start))
}

/// Official `initHideAndSeekPlay`'s checks, in its order.
fn check_init(
    world: &World,
    player: Entity,
    map_id: u32,
    players: &BTreeSet<Uid>,
) -> Result<ActivityId, Retcode> {
    let activity = opening_hide_and_seek(world, player).ok_or(Retcode::ACTIVITY_CLOSE)?;
    let held = state(world, player, activity);
    if held.in_play || held.cur_map_id != 0 {
        return Err(Retcode::FAIL);
    }
    let uid = world.get::<PlayerUid>(player).ok_or(Retcode::FAIL)?.0;
    if world.resource::<WorldOwner>().uid != uid {
        return Err(Retcode::DRAFT_NOT_IN_MY_WORLD);
    }
    let presence = world.get::<ScenePresence>(player).ok_or(Retcode::FAIL)?;
    if presence.kind != SceneKind::BigWorld {
        return Err(Retcode::FAIL);
    }
    let data = world.resource::<GameData>().0.clone();
    if data.activity().hide_and_seek.maps.get(map_id).is_none() {
        return Err(Retcode::FAIL);
    }
    if !(2..=4).contains(&players.len()) {
        return Err(Retcode::FAIL);
    }
    Ok(activity)
}

/// Official `getPlayerHiderCount` of each player, then the pick.
fn hunter_of(world: &World, players: &BTreeSet<Uid>) -> Option<Uid> {
    let index = world.resource::<PlayerIndex>();
    let count = |uid: &Uid| {
        index
            .get(*uid)
            .map_or(0, |player| hider_count(world, player))
    };
    let counts: BTreeMap<Uid, u32> = players.iter().map(|uid| (*uid, count(uid))).collect();
    choose_hunter(&counts)
}

/// Official `addAndLogPlayerIndentity` on the entered player's activity of the play.
fn on_entered(world: &mut World, event: &HideAndSeekEntered) {
    let Some(player) = world.resource::<PlayerIndex>().get(event.uid) else {
        return;
    };
    count_identity(world, player, ActivityId(event.activity_id), event.camp);
}

/// Official `doPlayerDisappearPunish`'s bans, the missed time counted on each player's activity.
fn on_disappeared(world: &mut World, event: &HideAndSeekDisappeared) {
    let activity = ActivityId(event.activity_id);
    let Some(rule) = disappear_rule(activity) else {
        return;
    };

    for &(uid, disappearance) in &event.players {
        let Some(player) = world.resource::<PlayerIndex>().get(uid) else {
            continue;
        };
        let bans = match disappearance {
            Disappearance::Disconnected => 1,
            Disappearance::Away { secs } => count_away(world, player, activity, secs, rule),
        };
        for _ in 0..bans {
            force_quit(world, player, event.match_id);
        }
    }
}

/// Official `onEnd`'s `onHideAndSeekEnd` on the owner's own play, and each kept team back.
fn on_ended(world: &mut World, event: &HideAndSeekEnded) {
    give_teams_back(world);
    let Some(owner) = world.resource::<PlayerIndex>().get(event.owner) else {
        return;
    };
    let Some(activity) = opening_hide_and_seek(world, owner) else {
        return;
    };

    // The index starts over at login, so a stale play's may name a newer running play.
    let ours = state(world, owner, activity).play_index == event.play_index;
    if ours && running_play(world, owner).is_none() {
        end_play(world, owner);
    }
}

/// Official `kickOrTransferPlayerOnEnd`'s re-entry rebuilds each team; here the kept one returns.
fn give_teams_back(world: &mut World) {
    let mut plays = world.query_filtered::<(), With<HideAndSeekPlay>>();
    if plays.iter(world).next().is_some() {
        return;
    }

    let mut kept = world.query::<(Entity, &TeamBeforePick)>();
    let kept: Vec<(Entity, Option<MpTeam>)> = kept
        .iter(world)
        .map(|(player, team)| (player, team.0.clone()))
        .collect();
    for (player, team) in kept {
        world.entity_mut(player).remove::<TeamBeforePick>();
        restore_mp_team(world, player, team);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_feature_activity::{RawActivityEntry, apply_calendar};
    use open_shen_player_core::scene_progress::unlock_area;
    use open_shen_resources::{
        ActivityTables, HideAndSeekBasicRow, HideAndSeekCamp, HideAndSeekMapRow, HideAndSeekTables,
        MatchCond, NewActivityRow, NewActivityType, ResourcePack, Table, TypeName,
    };
    use open_shen_types::{SceneId, UnixMillis};

    use super::*;
    use crate::runtime::testing::{LEVEL, fixture_pack};

    const OWNER: Uid = Uid(1);
    const GUEST: Uid = Uid(2);
    const ACTIVITY: u32 = 5111;
    const MAP: u32 = 1_001_039;
    const LIMITED_MAP: u32 = 1_001_028;
    const UNKNOWN_COND_MAP: u32 = 1_001_030;
    /// Locked behind scene 3's area 4, though the map's own scene is another.
    const AWAY_MAP: u32 = 1_001_031;
    /// The minimal pack's level 1 area of scene 3.
    const AREA: u32 = 4;
    const MATCH: u32 = 1001;
    const UNFINISHED_QUEST: u32 = 201_310;
    const THIRD: Uid = Uid(3);
    /// 2026-11-18 03:00 UTC.
    const NOW: UnixMillis = UnixMillis(1_794_970_800_000);
    const DAY_MS: u64 = 86_400_000;

    #[test]
    fn only_the_owner_s_kick_bans_the_owner_and_a_shutdown_bans_nobody() {
        use open_shen_transport::tunnel::CloseReason;
        use open_shen_world_scene::enter::ArrivalFrom;

        use crate::coop::Return;

        let back = |reason| Return {
            uid: GUEST,
            reason,
            from: ArrivalFrom::Elsewhere,
        };
        let kick = LeaveReason::Transfer(Target::Own(back(TransferReason::TeamKick)));
        let leave_home = LeaveReason::Transfer(Target::Own(back(TransferReason::TeamBack)));
        let go_home = LeaveReason::Transfer(Target::Player(GUEST));
        let logouts = [
            LeaveReason::Logout,
            LeaveReason::GraceExpired,
            LeaveReason::Disconnect(CloseReason::PingTimeout),
            LeaveReason::Kick(CloseReason::ServerKick),
        ];

        assert_eq!(
            leave_world_reason(GUEST, kick, None),
            Some(LeaveWorldReason::KickByOwner)
        );
        for back in [leave_home, go_home] {
            assert_eq!(
                leave_world_reason(GUEST, back, None),
                Some(LeaveWorldReason::BackMyWorld)
            );
        }
        for logout in logouts {
            assert_eq!(
                leave_world_reason(GUEST, logout, None),
                Some(LeaveWorldReason::Logout)
            );
        }
        for forgiven in [LeaveReason::Shutdown, LeaveReason::ForeignWrite] {
            assert_eq!(leave_world_reason(GUEST, forgiven, None), None);
        }
    }

    #[test]
    fn any_other_transfer_out_bans_nobody() {
        use open_shen_world_scene::enter::ArrivalFrom;

        use crate::coop::Return;

        let jump = Return {
            uid: OWNER,
            reason: TransferReason::TransPoint,
            from: ArrivalFrom::Elsewhere,
        };
        let away = [
            LeaveReason::Transfer(Target::Home(OWNER)),
            LeaveReason::Transfer(Target::Player(GUEST)),
            LeaveReason::Transfer(Target::Own(jump)),
        ];

        for reason in away {
            assert_eq!(leave_world_reason(OWNER, reason, None), None);
        }
    }

    #[test]
    fn a_dissolve_s_guest_leaves_as_a_logout_unless_its_host_s_leave_is_forgiven() {
        let home = LeaveReason::Transfer(Target::Player(GUEST));
        let host_home = LeaveReason::Transfer(Target::Home(OWNER));

        for host in [LeaveReason::Logout, host_home] {
            assert_eq!(
                leave_world_reason(GUEST, home, Some(host)),
                Some(LeaveWorldReason::Logout)
            );
        }
        for host in [LeaveReason::Shutdown, LeaveReason::ForeignWrite] {
            assert_eq!(leave_world_reason(GUEST, home, Some(host)), None);
        }
    }

    fn pack() -> ResourcePack {
        let mut pack = fixture_pack();
        let activity = NewActivityRow {
            activity_id: ACTIVITY,
            activity_type: TypeName::Known(NewActivityType::Hideandseek),
            ..NewActivityRow::default()
        };
        let map = HideAndSeekMapRow {
            id: MAP,
            scene_id: SceneId(3),
            duration_list: vec![10, 70, 40, 240, 20],
            ..HideAndSeekMapRow::default()
        };
        let quest = MatchCond {
            limit: MatchLimit::QuestFinish,
            param: UNFINISHED_QUEST,
        };
        let limited = HideAndSeekMapRow {
            id: LIMITED_MAP,
            cond: vec![quest, MatchCond::default()],
            ..map.clone()
        };
        let unknown = MatchCond {
            limit: MatchLimit::Unknown,
            param: 1,
        };
        let unknown = HideAndSeekMapRow {
            id: UNKNOWN_COND_MAP,
            cond: vec![unknown],
            ..map.clone()
        };
        let area = MatchCond {
            limit: MatchLimit::MapUnlock,
            param: AREA,
        };
        let away = HideAndSeekMapRow {
            id: AWAY_MAP,
            scene_id: SceneId(5),
            cond: vec![area],
            ..map.clone()
        };
        let basic = HideAndSeekBasicRow {
            id: 2,
            activity_id: ACTIVITY,
            map_list: vec![LIMITED_MAP, MAP, UNKNOWN_COND_MAP, AWAY_MAP],
            ..HideAndSeekBasicRow::default()
        };
        pack.set_activity(ActivityTables {
            activities: Table::from_rows("activities", vec![activity]).unwrap(),
            hide_and_seek: HideAndSeekTables {
                maps: Table::from_rows("maps", vec![map, limited, unknown, away]).unwrap(),
                basics: Table::from_rows("basics", vec![basic]).unwrap(),
                ..HideAndSeekTables::default()
            },
            ..ActivityTables::default()
        });
        pack
    }

    /// The owner, and `guest` when given, in the owner's big world, standing in scene 3.
    fn fixture(guest: Option<Uid>) -> (World, Entity, Option<Entity>) {
        let mut registrar = Registrar::new();
        registrar.add(crate::login::plugin());
        registrar.add(open_shen_world_play::PLUGIN);
        registrar.add(open_shen_feature_activity::PLUGIN);
        registrar.add(crate::seam::PLUGIN);
        registrar.persist(LEVEL);
        let registry = Arc::new(registrar.finish().unwrap());
        let init = WorldInit {
            owner: OWNER,
            kind: WorldKind::Big,
            seed: 1,
            data: Arc::new(pack()),
            now: NOW,
        };
        let mut world = registry.new_world(&init, &|_| {}).world;
        let mut restore = |uid, role| {
            registry
                .restore_player(&mut world, uid, &SaveEnvelope::default(), role)
                .unwrap()
        };
        let owner = restore(OWNER, WorldRole::Owner);
        let guest = guest.map(|uid| restore(uid, WorldRole::Guest));
        let scene = world.spawn_empty().id();
        for player in [Some(owner), guest].into_iter().flatten() {
            let presence = ScenePresence {
                scene,
                scene_id: SceneId(3),
                kind: SceneKind::BigWorld,
            };
            world.entity_mut(player).insert(presence);
        }
        (world, owner, guest)
    }

    fn ended(play_index: u32) -> HideAndSeekEnded {
        HideAndSeekEnded {
            owner: OWNER,
            play_index,
        }
    }

    fn open(world: &mut World) {
        let entry = RawActivityEntry {
            id: ACTIVITY * 1000 + 1,
            ref_id: ACTIVITY,
            begin: NOW,
            end: UnixMillis(NOW.0 + DAY_MS),
            conditions: Vec::new(),
            payload: Vec::new(),
        };
        apply_calendar(world, 1, [entry]);
    }

    #[test]
    fn a_disconnected_player_is_banned_once_and_a_returned_one_by_its_missed_seek() {
        use open_shen_feature_match::punish::MatchPunish;

        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        open(&mut world);
        let disappeared = HideAndSeekDisappeared {
            activity_id: ACTIVITY,
            match_id: MATCH,
            players: vec![
                (OWNER, Disappearance::Disconnected),
                (GUEST, Disappearance::Away { secs: 301 }),
            ],
        };

        on_disappeared(&mut world, &disappeared);

        let times = |player| {
            let punishes = world.get::<MatchPunish>(player);
            punishes
                .and_then(|held| held.entries.get(&MATCH))
                .map(|entry| entry.times)
        };
        assert_eq!((times(owner), times(guest)), (Some(1), Some(2)));
    }

    #[test]
    fn a_start_takes_every_world_player_with_the_lowest_uid_as_hunter() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);

        let (activity, start) = check_start(&world, owner, MAP).unwrap();

        assert_eq!(activity, ActivityId(ACTIVITY));
        let expected = HideAndSeekStart {
            map_id: MAP,
            activity_id: ACTIVITY,
            owner: OWNER,
            hunter: OWNER,
            players: BTreeSet::from([OWNER, GUEST]),
            match_id: 0,
        };
        assert_eq!(start, expected);
    }

    #[test]
    fn a_start_takes_the_player_with_the_most_plays_as_a_hider_as_hunter() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        open(&mut world);
        let prey = |uid| HideAndSeekEntered {
            uid,
            activity_id: ACTIVITY,
            camp: HideAndSeekCamp::Prey,
        };

        on_entered(&mut world, &prey(GUEST));
        on_entered(&mut world, &prey(GUEST));
        on_entered(&mut world, &prey(OWNER));

        assert_eq!(hider_count(&world, guest), 2);
        assert_eq!(hider_count(&world, owner), 1);
        assert_eq!(check_start(&world, owner, MAP).unwrap().1.hunter, GUEST);
        let hunter = HideAndSeekEntered {
            camp: HideAndSeekCamp::Hunter,
            ..prey(GUEST)
        };
        on_entered(&mut world, &hunter);
        assert_eq!(hider_count(&world, guest), 0);
        assert_eq!(check_start(&world, owner, MAP).unwrap().1.hunter, OWNER);
    }

    #[test]
    fn a_start_is_refused_without_the_activity_a_guest_or_a_second_player() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        let refusal = |world: &World, player, map| check_start(world, player, map).err();
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::ACTIVITY_CLOSE));

        open(&mut world);
        assert_eq!(
            refusal(&world, guest, MAP),
            Some(Retcode::DRAFT_NOT_IN_MY_WORLD)
        );
        assert_eq!(refusal(&world, owner, 1), Some(Retcode::FAIL));
        world.get_mut::<ScenePresence>(owner).unwrap().kind = SceneKind::Dungeon;
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::FAIL));
        world.get_mut::<ScenePresence>(owner).unwrap().kind = SceneKind::BigWorld;
        set_in_play(&mut world, owner, ActivityId(ACTIVITY), MAP);
        assert_eq!(refusal(&world, owner, MAP), Some(Retcode::FAIL));

        let (mut alone, owner, _) = fixture(None);
        open(&mut alone);
        assert_eq!(refusal(&alone, owner, MAP), Some(Retcode::FAIL));
    }

    #[test]
    fn a_guest_s_request_goes_through_the_world_owner_s_activity() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        assert_eq!(activity_holder(&world, guest), None);

        open(&mut world);
        assert_eq!(activity_holder(&world, owner), Some(owner));
        assert_eq!(activity_holder(&world, guest), Some(owner));

        let elsewhere = world.spawn_empty().id();
        world.get_mut::<ScenePresence>(owner).unwrap().scene = elsewhere;
        assert_eq!(activity_holder(&world, guest), None);
        assert_eq!(activity_holder(&world, owner), Some(owner));
    }

    #[test]
    fn the_end_of_the_play_clears_the_activity() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);
        let activity = ActivityId(ACTIVITY);
        assert_eq!(next_play_index(&mut world, owner, activity), Ok(1));
        set_in_play(&mut world, owner, activity, MAP);

        on_ended(&mut world, &ended(1));

        let held = state(&world, owner, activity);
        assert_eq!(
            (held.play_index, held.cur_map_id, held.in_play),
            (1, 0, false)
        );
        assert!(check_start(&world, owner, MAP).is_ok());
        assert_eq!(running_play(&world, owner), None);
    }

    #[test]
    fn an_end_naming_another_play_leaves_the_activity_in_play() {
        let (mut world, owner, _) = fixture(Some(GUEST));
        open(&mut world);
        let activity = ActivityId(ACTIVITY);
        next_play_index(&mut world, owner, activity).unwrap();
        assert_eq!(next_play_index(&mut world, owner, activity), Ok(2));
        set_in_play(&mut world, owner, activity, MAP);

        on_ended(&mut world, &ended(1));

        let held = state(&world, owner, activity);
        assert_eq!((held.play_index, held.in_play), (2, true));
    }

    #[test]
    fn the_matched_hunter_is_the_first_with_the_most_plays_as_a_hider() {
        let pick = |team: &[(u32, u32)]| {
            let team: Vec<(Uid, u32)> = team
                .iter()
                .map(|(uid, count)| (Uid(*uid), *count))
                .collect();
            match_hunter(&team)
        };

        assert_eq!(pick(&[(3, 0), (1, 0), (2, 0)]), Some(Uid(3)));
        assert_eq!(pick(&[(3, 1), (1, 4), (2, 4)]), Some(Uid(1)));
        assert_eq!(pick(&[]), None);
    }

    #[test]
    fn a_matched_start_takes_the_team_before_its_guests_arrive() {
        let (mut world, owner, _) = fixture(None);
        open(&mut world);
        let team = [(OWNER, 0), (THIRD, 1), (GUEST, 1)];

        let (activity, start) = check_match_start(&world, owner, MATCH, MAP, &team).unwrap();

        assert_eq!(activity, ActivityId(ACTIVITY));
        let expected = HideAndSeekStart {
            map_id: MAP,
            activity_id: ACTIVITY,
            owner: OWNER,
            hunter: THIRD,
            players: BTreeSet::from([OWNER, GUEST, THIRD]),
            match_id: MATCH,
        };
        assert_eq!(start, expected);
    }

    #[test]
    fn a_matched_start_is_refused_off_the_owner_on_a_limited_map_or_for_a_lone_player() {
        let (mut world, owner, guest) = fixture(Some(GUEST));
        let guest = guest.unwrap();
        open(&mut world);
        let team = [(OWNER, 0), (GUEST, 0)];
        let refusal = |player, map, team: &[(Uid, u32)]| {
            check_match_start(&world, player, MATCH, map, team).err()
        };

        assert_eq!(
            refusal(guest, MAP, &team),
            Some(Retcode::MP_NOT_IN_MY_WORLD)
        );
        assert_eq!(
            refusal(owner, LIMITED_MAP, &team),
            Some(Retcode::HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN)
        );
        assert_eq!(
            refusal(owner, 1, &team),
            Some(Retcode::HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN)
        );
        assert_eq!(refusal(owner, MAP, &team[..1]), Some(Retcode::FAIL));
        assert_eq!(refusal(owner, MAP, &[]), Some(Retcode::FAIL));
    }

    #[test]
    fn the_general_match_check_sends_the_activitys_maps_whose_conds_hold() {
        let (mut world, owner, _) = fixture(None);
        let check = |world: &World, sub_type, params: &[u32]| {
            super::super::matched_play::check_general_match(world, owner, sub_type, params)
        };
        let hide = HIDE_MATCH_SUB_TYPE;
        assert_eq!(check(&world, hide, &[]), Err(Retcode::ACTIVITY_CLOSE));

        open(&mut world);

        let met = ActivityMatch {
            params: vec![MAP],
            limited: true,
        };
        assert_eq!(check(&world, hide, &[]), Ok(met));
        assert_eq!(check(&world, hide, &[MAP]), Err(Retcode::FAIL));
        let island = "MATCH_SUB_TYPE_ISLAND_PARTY";
        assert_eq!(check(&world, island, &[1]), Err(Retcode::ACTIVITY_CLOSE));
    }

    #[test]
    fn a_map_with_an_unknown_cond_type_is_limited_for_the_match_and_its_start() {
        let (mut world, owner, _) = fixture(None);
        open(&mut world);
        let team = [(OWNER, 0), (GUEST, 0)];

        let met = check_general_match(&world, owner, &[]).unwrap();
        let refused = check_match_start(&world, owner, MATCH, UNKNOWN_COND_MAP, &team).err();

        assert!(!met.params.contains(&UNKNOWN_COND_MAP));
        assert_eq!(refused, Some(Retcode::HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN));
    }

    #[test]
    fn a_map_unlock_reads_the_current_scene_to_match_and_the_maps_scene_to_start() {
        let (mut world, owner, _) = fixture(None);
        open(&mut world);
        assert!(unlock_area(&mut world, owner, SceneId(3), AREA));
        let team = [(OWNER, 0), (GUEST, 0)];

        let met = check_general_match(&world, owner, &[]).unwrap();
        let refused = check_match_start(&world, owner, MATCH, AWAY_MAP, &team).err();

        assert_eq!(met.params, [MAP, AWAY_MAP]);
        assert_eq!(refused, Some(Retcode::HIDE_AND_SEEK_PLAY_MAP_NOT_OPEN));
    }
}
