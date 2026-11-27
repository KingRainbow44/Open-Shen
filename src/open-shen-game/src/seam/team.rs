//! Team requests: player-core edits the presets, the scene team follows `ActiveTeam`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::by_guid_with_trials;
use open_shen_player_core::team::counters::notify_counters;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_core::team::{
    TeamId, add_backup, change_avatar, choose_team, del_backup, lock, rename, set_mp_team,
    set_up_team, specified,
};
use open_shen_proto::game::{
    AddBackupAvatarTeamReq, AddBackupAvatarTeamRsp, ChangeAvatarReq, ChangeAvatarRsp,
    ChangeMpTeamAvatarReq, ChangeMpTeamAvatarRsp, ChangeTeamNameReq, ChangeTeamNameRsp,
    ChooseCurAvatarTeamReq, ChooseCurAvatarTeamRsp, DelBackupAvatarTeamReq, DelBackupAvatarTeamRsp,
    Retcode, SetUpAvatarTeamReq, SetUpAvatarTeamRsp,
};
use open_shen_types::{Guid, LifeState, SceneId};
use open_shen_world_combat::{Life, saved_view};
use open_shen_world_scene::enter::{ScenePresence, in_dungeon, is_entering};
use open_shen_world_scene::events::{SceneInitFinished, SceneTeamChanged};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::team::{
    Host, OnField, allowed_avatars_now, current_avatar, field_players_counting,
};

use super::scene::retcode;

pub(super) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.may_enter.push(may_enter_scene);
        hooks.joining.push(specified::enter_scene);
    });
    r.on_request(set_up_avatar_team);
    r.on_request(choose_cur_avatar_team);
    r.on_request(change_avatar_req);
    r.on_request(add_backup_avatar_team);
    r.on_request(del_backup_avatar_team);
    r.on_request(change_team_name);
    r.on_request(change_mp_team_avatar);
    r.on_event(counters_after_scene_init);
    r.on_event(counters_after_team_change);
}

fn counters_after_scene_init(world: &mut World, event: &SceneInitFinished) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify_counters(world, player);
    }
}

fn counters_after_team_change(world: &mut World, event: &SceneTeamChanged) {
    if let Some(player) = world.resource::<PlayerIndex>().get(event.uid) {
        notify_counters(world, player);
    }
}

fn set_up_avatar_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: SetUpAvatarTeamReq,
) -> SetUpAvatarTeamRsp {
    let guids: Vec<Guid> = req
        .avatar_team_guid_list
        .iter()
        .copied()
        .map(Guid)
        .collect();
    let result = check_safe_state(world, ctx.player).and_then(|()| {
        let dead = dead_avatars(world);
        let (team, lead) = (TeamId(req.team_id), Guid(req.cur_avatar_guid));
        set_up_team(world, ctx.player, team, &guids, lead, |avatar| {
            !dead.contains(&avatar)
        })
    });
    SetUpAvatarTeamRsp {
        avatar_team_guid_list: req.avatar_team_guid_list,
        cur_avatar_guid: req.cur_avatar_guid,
        team_id: req.team_id,
        retcode: retcode(result),
        ..SetUpAvatarTeamRsp::default()
    }
}

fn choose_cur_avatar_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChooseCurAvatarTeamReq,
) -> ChooseCurAvatarTeamRsp {
    let result = check_safe_state(world, ctx.player).and_then(|()| {
        let dead = dead_avatars(world);
        choose_team(world, ctx.player, TeamId(req.team_id), |avatar| {
            !dead.contains(&avatar)
        })
    });
    ChooseCurAvatarTeamRsp {
        cur_team_id: if result.is_ok() { req.team_id } else { 0 },
        retcode: retcode(result),
        ..ChooseCurAvatarTeamRsp::default()
    }
}

/// Official `onChangeAvatarReq`: a transfer refuses before the guid is echoed.
fn change_avatar_req(world: &mut World, ctx: &HandlerCtx, req: ChangeAvatarReq) -> ChangeAvatarRsp {
    if is_entering(world, ctx.player) {
        return ChangeAvatarRsp {
            retcode: Retcode::AVATAR_NOT_ON_SCENE.0,
            ..ChangeAvatarRsp::default()
        };
    }
    let guid = Guid(req.guid);
    let result = if guid != Guid(0) && !is_on_field(world, ctx.player, guid) {
        Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM)
    } else {
        let dead = dead_avatars(world);
        change_avatar(world, ctx.player, guid, |avatar| !dead.contains(&avatar))
    };
    ChangeAvatarRsp {
        cur_guid: req.guid,
        skill_id: req.skill_id,
        retcode: retcode(result),
        ..ChangeAvatarRsp::default()
    }
}

fn add_backup_avatar_team(
    world: &mut World,
    ctx: &HandlerCtx,
    _: AddBackupAvatarTeamReq,
) -> AddBackupAvatarTeamRsp {
    AddBackupAvatarTeamRsp {
        retcode: retcode(add_backup(world, ctx.player).map(drop)),
        ..AddBackupAvatarTeamRsp::default()
    }
}

fn del_backup_avatar_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: DelBackupAvatarTeamReq,
) -> DelBackupAvatarTeamRsp {
    let team = TeamId(req.backup_avatar_team_id);
    DelBackupAvatarTeamRsp {
        backup_avatar_team_id: req.backup_avatar_team_id,
        retcode: retcode(del_backup(world, ctx.player, team)),
        ..DelBackupAvatarTeamRsp::default()
    }
}

fn change_team_name(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChangeTeamNameReq,
) -> ChangeTeamNameRsp {
    let team = TeamId(u32::try_from(req.team_id).unwrap_or_default());
    let (team_name, retcode) = match rename(world, ctx.player, team, &req.team_name) {
        Ok(name) => (name, Retcode::SUCC),
        Err(retcode) => (String::new(), retcode),
    };
    ChangeTeamNameRsp {
        team_id: req.team_id,
        team_name,
        retcode: retcode.0,
        ..ChangeTeamNameRsp::default()
    }
}

/// Official `onChangeMpTeamAvatarReq`: no safe state check, the share from `getAllowAvatarNum`.
fn change_mp_team_avatar(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ChangeMpTeamAvatarReq,
) -> ChangeMpTeamAvatarRsp {
    let guids: Vec<Guid> = req.avatar_guid_list.iter().copied().map(Guid).collect();
    let facts = WorldFacts::of(world, ctx.player);
    let host = if facts.is_host { Host::Yes } else { Host::No };
    let allowed = allowed_avatars_now(world, field_players_counting(world, ctx.player), host);
    let allowed = usize::try_from(allowed).unwrap_or(usize::MAX);

    let dead = dead_avatars(world);
    let lead = Guid(req.cur_avatar_guid);
    let result = set_mp_team(world, ctx.player, &guids, lead, allowed, |avatar| {
        !dead.contains(&avatar)
    });

    ChangeMpTeamAvatarRsp {
        avatar_guid_list: req.avatar_guid_list,
        cur_avatar_guid: req.cur_avatar_guid,
        retcode: retcode(result),
        ..ChangeMpTeamAvatarRsp::default()
    }
}

/// Official `isMyAvatarInSceneTeam`: in co-op, only the player's share of the field counts.
fn is_on_field(world: &World, player: Entity, guid: Guid) -> bool {
    by_guid_with_trials(world, player, guid)
        .is_some_and(|avatar| world.get::<OnField>(avatar).is_some())
}

/// Official `checkIsInSafeStateForChangeTeam`, short of the unbuilt `IS_IN_LOCK_AVATAR` team.
fn check_safe_state(world: &mut World, player: Entity) -> Result<(), Retcode> {
    if in_dungeon(world, player) {
        return Err(Retcode::IS_IN_DUNGEON);
    }
    if is_entering(world, player) {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    if lock::is_locked(world, player) {
        return Err(Retcode::IS_IN_LOCK_AVATAR_QUEST);
    }
    let current = current_avatar(world, player).ok_or(Retcode::CAN_NOT_FIND_AVATAR)?;
    if dead_avatars(world).contains(&current) {
        return Err(Retcode::AVATAR_NOT_ALIVE);
    }
    if in_specified_scene(world, player) {
        return Err(Retcode::IS_IN_LOCK_AVATAR_QUEST);
    }
    Ok(())
}

/// The scene row, as official: a quest lock may have replaced the specified team since entry.
fn in_specified_scene(world: &World, player: Entity) -> bool {
    let Some(presence) = world.get::<ScenePresence>(player) else {
        return false;
    };

    let data = world.resource::<GameData>();
    data.0
        .scene()
        .scenes
        .get(presence.scene_id)
        .is_some_and(|row| !row.specified_avatar_list.is_empty())
}

/// Official `beginEnterScene`'s refusal of a listed scene with no listed avatar owned.
fn may_enter_scene(world: &World, player: Entity, scene_id: SceneId) -> bool {
    let data = world.resource::<GameData>();
    data.0.scene().scenes.get(scene_id).is_none_or(|row| {
        specified::may_enter(
            world,
            player,
            &row.specified_avatar_list,
            row.max_specified_avatar_num,
        )
    })
}

/// Live life where world-combat has it, else the saved one an off-field avatar keeps.
pub(super) fn dead_avatars(world: &mut World) -> Vec<Entity> {
    let avatars: Vec<Entity> = world
        .query_filtered::<Entity, With<Avatar>>()
        .iter(world)
        .collect();
    avatars
        .into_iter()
        .filter(|avatar| {
            let state = world
                .get::<Life>(*avatar)
                .map(|life| life.state)
                .or_else(|| saved_view(world, *avatar).map(|(_, life)| life));
            state.is_some_and(|state| state != LifeState::Alive)
        })
        .collect()
}
