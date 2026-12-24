//! Team requests: player-core edits the presets, the scene team follows `ActiveTeam`.

use open_shen_ecs::prelude::*;
use open_shen_player_core::avatar::by_guid_with_trials;
use open_shen_player_core::team::counters::notify_counters;
use open_shen_player_core::team::facts::WorldFacts;
use open_shen_player_core::team::{
    TeamId, TeamRules, Teams, add_backup, change_avatar, choose_team, del_backup, lock, move_team,
    rename, replace_current, revived_share, set_dungeon_team, set_mp_team,
    set_mp_team_after_revive, set_up_team, specified,
};
use open_shen_proto::game::{
    AddBackupAvatarTeamReq, AddBackupAvatarTeamRsp, ChangeAvatarReq, ChangeAvatarRsp,
    ChangeMpTeamAvatarReq, ChangeMpTeamAvatarRsp, ChangeTeamNameReq, ChangeTeamNameRsp,
    ChooseCurAvatarTeamReq, ChooseCurAvatarTeamRsp, DelBackupAvatarTeamReq, DelBackupAvatarTeamRsp,
    MoveTeamReq, MoveTeamRsp, PersistentDungeonSwitchAvatarReq, PersistentDungeonSwitchAvatarRsp,
    QuestDungeonSwitchAvatarReq, QuestDungeonSwitchAvatarRsp, Retcode, SetUpAvatarTeamReq,
    SetUpAvatarTeamRsp,
};
use open_shen_types::{Guid, LifeState, SceneId};
use open_shen_world_combat::{Life, saved_view};
use open_shen_world_dungeon::instance::dungeon_of;
use open_shen_world_dungeon::{DungeonScene, tower};
use open_shen_world_scene::enter::{ScenePresence, in_dungeon, is_entering};
use open_shen_world_scene::events::{SceneInitFinished, SceneTeamChanged};
use open_shen_world_scene::info::InfoHooks;
use open_shen_world_scene::team::{
    Host, OnField, allowed_avatars_now, current_avatar, field_players_counting, on_field,
};
use tracing::debug;

use crate::seam::scene::retcode;

pub(in crate::seam) fn register(r: &mut Registrar) {
    r.init_world(|world, _| {
        let mut hooks = world.resource_mut::<InfoHooks>();
        hooks.may_enter.push(may_enter_scene);
        hooks.joining.push(specified::enter_scene);
        hooks.joined.push(lead_with_the_entry);
    });

    r.on_request(set_up_avatar_team);
    r.on_request(choose_cur_avatar_team);
    r.on_request(change_avatar_req);
    r.on_request(add_backup_avatar_team);
    r.on_request(del_backup_avatar_team);
    r.on_request(move_avatar_team);
    r.on_request(change_team_name);
    r.on_request(change_mp_team_avatar);
    r.on_request(switch_persistent_dungeon_team);
    r.on_request(switch_quest_dungeon_team);
    r.on_event(counters_after_scene_init);
    r.on_event(counters_after_team_change);
}

/// A co-op entry led by its share's first, the team's lead outside it, hands the lead over.
fn lead_with_the_entry(world: &mut World, player: Entity) {
    let Some(lead) = current_avatar(world, player) else {
        return;
    };

    let field = on_field(world, player);
    let on = world
        .get::<ActiveTeam>(player)
        .is_some_and(|team| field.contains(&team.current));
    if on {
        return;
    }

    if let Err(retcode) = replace_current(world, player, lead) {
        debug!("{player} could not lead with {lead} on entry: {retcode:?}");
    }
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
    let result = check_set_up(world, ctx.player).and_then(|()| {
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

/// A tower level refuses before the safe state check.
fn check_set_up(world: &mut World, player: Entity) -> Result<(), Retcode> {
    if tower::in_level(world, player) {
        return Err(Retcode::IN_TOWER_LEVEL);
    }

    check_safe_state(world, player)
}

/// `SetUpAvatarTeamReq` on the current team, the first guid leading.
pub(crate) fn set_up_current_team(
    world: &mut World,
    player: Entity,
    guids: &[Guid],
) -> Result<(), Retcode> {
    check_safe_state(world, player)?;
    let team = world.get::<Teams>(player).ok_or(Retcode::FAIL)?.current;
    let lead = *guids.first().ok_or(Retcode::FAIL)?;
    let dead = dead_avatars(world);

    set_up_team(world, player, team, guids, lead, |avatar| {
        !dead.contains(&avatar)
    })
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

/// A transfer refuses before the guid is echoed.
fn change_avatar_req(world: &mut World, ctx: &HandlerCtx, req: ChangeAvatarReq) -> ChangeAvatarRsp {
    if is_entering(world, ctx.player) {
        return ChangeAvatarRsp {
            retcode: Retcode::AVATAR_NOT_ON_SCENE.0,
            ..ChangeAvatarRsp::default()
        };
    }
    let result = change_on_field_avatar(world, ctx.player, Guid(req.guid));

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

fn move_avatar_team(world: &mut World, ctx: &HandlerCtx, req: MoveTeamReq) -> MoveTeamRsp {
    let (from, to) = (TeamId(req.from_team_id), TeamId(req.to_team_id));
    MoveTeamRsp {
        retcode: retcode(move_team(world, ctx.player, from, to)),
        from_team_id: req.from_team_id,
        to_team_id: req.to_team_id,
        ..MoveTeamRsp::default()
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

/// Sets the co-op share, with no safe state check.
///
/// The allowed size follows the players counted on the field.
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

fn switch_persistent_dungeon_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: PersistentDungeonSwitchAvatarReq,
) -> PersistentDungeonSwitchAvatarRsp {
    let lead = req.cur_avatar_guid;
    let result = switch_dungeon_team(world, ctx.player, &req.avatar_team_guid_list, lead);

    PersistentDungeonSwitchAvatarRsp {
        avatar_team_guid_list: req.avatar_team_guid_list,
        cur_avatar_guid: lead,
        retcode: retcode(result),
        ..PersistentDungeonSwitchAvatarRsp::default()
    }
}

fn switch_quest_dungeon_team(
    world: &mut World,
    ctx: &HandlerCtx,
    req: QuestDungeonSwitchAvatarReq,
) -> QuestDungeonSwitchAvatarRsp {
    let lead = req.cur_avatar_guid;
    let result = switch_dungeon_team(world, ctx.player, &req.avatar_team_guid_list, lead);

    QuestDungeonSwitchAvatarRsp {
        avatar_team_guid_list: req.avatar_team_guid_list,
        cur_avatar_guid: lead,
        retcode: retcode(result),
        ..QuestDungeonSwitchAvatarRsp::default()
    }
}

/// The team page of a dungeon's checkpoint, which leaves the saved teams alone.
fn switch_dungeon_team(
    world: &mut World,
    player: Entity,
    guids: &[u64],
    lead: u64,
) -> Result<(), Retcode> {
    let has_checkpoints = dungeon_of(world, player)
        .and_then(|scene| world.get::<DungeonScene>(scene))
        .is_some_and(|instance| instance.def.kind.has_team_checkpoints());
    if !has_checkpoints {
        return Err(Retcode::FAIL);
    }

    check_free_to_change(world, player)?;
    let guids: Vec<Guid> = guids.iter().copied().map(Guid).collect();
    let dead = dead_avatars(world);

    set_dungeon_team(world, player, &guids, Guid(lead), |avatar| {
        !dead.contains(&avatar)
    })
}

/// Adds a revived avatar to the co-op share.
///
/// Outside co-op `set_mp_team` refuses it.
pub(super) fn add_revived_to_share(world: &mut World, player: Entity, revived: Guid) {
    let field = on_field(world, player);
    let share: Vec<Guid> = field
        .iter()
        .filter_map(|avatar| world.get::<ObjectGuid>(*avatar).map(|guid| guid.0))
        .collect();
    if share.contains(&revived) {
        return;
    }

    if let Err(retcode) = check_safe_state(world, player) {
        debug!("revived {revived:?} stays off the co-op team: {retcode:?}");
        return;
    }

    let facts = WorldFacts::of(world, player);
    let host = if facts.is_host { Host::Yes } else { Host::No };
    let allowed = allowed_avatars_now(world, field_players_counting(world, player), host);
    let team_size = world.resource::<TeamRules>().team_size;
    let allowed = usize::try_from(allowed)
        .unwrap_or(usize::MAX)
        .min(team_size);
    let current = current_avatar(world, player)
        .and_then(|avatar| world.get::<ObjectGuid>(avatar).map(|guid| guid.0));
    let (guids, lead) = revived_share(&share, revived, current, allowed);

    let dead = dead_avatars(world);
    let result = set_mp_team_after_revive(world, player, &guids, lead, allowed, |avatar| {
        !dead.contains(&avatar)
    });

    if let Err(retcode) = result {
        debug!("revived {revived:?} stays off the co-op team: {retcode:?}");
    }
}

/// Runs the change avatar checks, then the change.
///
/// Guid 0 passes through to `change_avatar`.
pub(in crate::seam) fn change_on_field_avatar(
    world: &mut World,
    player: Entity,
    guid: Guid,
) -> Result<(), Retcode> {
    if is_entering(world, player) {
        return Err(Retcode::AVATAR_NOT_ON_SCENE);
    }
    if guid != Guid(0) && !is_on_field(world, player, guid) {
        return Err(Retcode::AVATAR_NOT_EXIST_IN_TEAM);
    }

    let dead = dead_avatars(world);

    change_avatar(world, player, guid, |avatar| !dead.contains(&avatar))
}

/// In co-op, only the player's share of the field counts.
fn is_on_field(world: &World, player: Entity, guid: Guid) -> bool {
    by_guid_with_trials(world, player, guid)
        .is_some_and(|avatar| world.get::<OnField>(avatar).is_some())
}

/// Refuses a team change in a dungeon, mid-entry, under a quest lock or with a dead avatar.
///
/// The lock-avatar team case is not built.
fn check_safe_state(world: &mut World, player: Entity) -> Result<(), Retcode> {
    if in_dungeon(world, player) {
        return Err(Retcode::IS_IN_DUNGEON);
    }

    check_free_to_change(world, player)
}

/// `check_safe_state` for a dungeon that lets its team change.
fn check_free_to_change(world: &mut World, player: Entity) -> Result<(), Retcode> {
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

/// Read from the scene row: a quest lock may have replaced the specified team since entry.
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

/// Refuses a scene with a specified avatar list when none of them is owned.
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
pub(in crate::seam) fn dead_avatars(world: &mut World) -> Vec<Entity> {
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

#[cfg(test)]
mod tests {
    use open_shen_player_core::team::{LastAvatarChange, TeamPreset, Teams};
    use open_shen_types::{DungeonId, EntityCategory, EntityId};
    use open_shen_world_dungeon::def::DungeonKind;
    use open_shen_world_dungeon::{TowerLevelPlan, TowerRun};
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::team::CurrentAvatar;
    use open_shen_world_scene::world::{WorldMode, set_mode};

    use super::*;
    use crate::coop::testing::{self, HOST};
    use crate::seam::facts::tests::{ELECTRO, HYDRO, PYRO, obtained, resonance_pack};

    /// The host in a multiplayer world on a team of three led by the second.
    fn host_led_by_the_second() -> (World, Entity, Vec<Entity>) {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        world.insert_resource(GameData(resonance_pack()));
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        let team = obtained(&mut world, host, &[PYRO, HYDRO, ELECTRO]);
        let guids: Vec<Guid> = team
            .iter()
            .map(|avatar| world.get::<ObjectGuid>(*avatar).unwrap().0)
            .collect();
        let preset = TeamPreset {
            last_current: Some(guids[1]),
            avatars: guids,
            ..TeamPreset::default()
        };

        let teams = Teams {
            presets: [(TeamId::FIRST, preset)].into(),
            current: TeamId::FIRST,
            ..Teams::default()
        };

        world.entity_mut(host).insert(teams);
        set_mode(&mut world, WorldMode::Multi);

        let (mut react, limits) = (registry.build_react(), SettleLimits::default());
        settle(&mut world, registry.routes(), &mut react, limits);
        assert_eq!(world.get::<ActiveTeam>(host).unwrap().current, team[1]);

        (world, host, team)
    }

    /// `field` in slot order, `lead` its current avatar, as an entry leaves them.
    fn place_field(world: &mut World, team: &[Entity], field: &[Entity], lead: Entity) {
        for avatar in team {
            world
                .entity_mut(*avatar)
                .remove::<(OnField, CurrentAvatar)>();
        }

        for (slot, avatar) in (0..).zip(field) {
            let weapon_id = EntityId::new(EntityCategory::Weapon, u32::from(slot) + 1).unwrap();
            let on_field = OnField { slot, weapon_id };
            world.entity_mut(*avatar).insert(on_field);
        }

        world.entity_mut(lead).insert(CurrentAvatar);
    }

    #[test]
    fn an_entry_led_by_a_share_without_the_teams_lead_hands_the_lead_to_it() {
        let (mut world, host, team) = host_led_by_the_second();
        place_field(&mut world, &team, &[team[0], team[2]], team[0]);

        lead_with_the_entry(&mut world, host);

        assert_eq!(world.get::<ActiveTeam>(host).unwrap().current, team[0]);
    }

    #[test]
    fn a_revive_inside_the_switch_cooldown_joins_the_share_as_its_lead() {
        let (mut world, host, team) = host_led_by_the_second();
        place_field(&mut world, &team, &[team[0], team[1]], team[1]);
        let facts = WorldFacts { world_mp: true, ..WorldFacts::of(&world, host) };
        world.entity_mut(host).insert(facts);
        let now = world.resource::<WallClock>().now();
        world.entity_mut(host).insert(LastAvatarChange(now));
        let revived = world.get::<ObjectGuid>(team[2]).unwrap().0;

        add_revived_to_share(&mut world, host, revived);

        let active = world.get::<ActiveTeam>(host).unwrap();
        assert_eq!(active.avatars, team);
        assert_eq!(active.current, team[2]);
    }

    #[test]
    fn a_team_set_up_in_a_tower_level_is_refused_before_the_dungeon_check() {
        let registry = testing::registry();
        let mut world = testing::world(&registry, HOST);
        let host = testing::player(&mut world, &registry, HOST, SceneKind::BigWorld);
        testing::into_dungeon(&mut world, host, DungeonKind::Tower);
        assert_eq!(check_set_up(&mut world, host), Err(Retcode::IS_IN_DUNGEON));

        let scene = world.get::<ScenePresence>(host).unwrap().scene;
        let plan = TowerLevelPlan {
            attempt: 1,
            dungeon_id: DungeonId(1),
            floor_id: 1001,
            level_index: 1,
            entry_point: None,
            buffs: Vec::new(),
            stars: Vec::new(),
            monster_level: 0,
            teams: Vec::new(),
            monthly_level_config_id: 0,
            floor_level_config_id: 0,
        };

        world.entity_mut(scene).insert(TowerRun::new(HOST, plan));

        assert_eq!(check_set_up(&mut world, host), Err(Retcode::IN_TOWER_LEVEL));
    }

    #[test]
    fn only_a_dungeon_with_team_checkpoints_lets_its_team_change() {
        let mirror = DungeonKind::from_name("DUNGEON_BIGWORLD_MIRROR");
        let cases = [
            (DungeonKind::Plot, Retcode::AVATAR_NOT_EXIST_IN_TEAM),
            (DungeonKind::Dreamland, Retcode::AVATAR_NOT_EXIST_IN_TEAM),
            (mirror, Retcode::AVATAR_NOT_EXIST_IN_TEAM),
            (DungeonKind::DailyFight, Retcode::FAIL),
            (DungeonKind::Tower, Retcode::FAIL),
        ];

        for (kind, code) in cases {
            let (mut world, host, team) = host_led_by_the_second();
            set_mode(&mut world, WorldMode::Single);
            place_field(&mut world, &team, &team, team[1]);
            testing::into_dungeon(&mut world, host, kind.clone());
            let facts = WorldFacts { in_dungeon: true, ..WorldFacts::default() };
            world.entity_mut(host).insert(facts);

            // An empty team gets past the dungeon check and fails on its missing lead.
            let refused = switch_dungeon_team(&mut world, host, &[], 1);
            assert_eq!(refused, Err(code), "{kind:?}");
        }
    }

    #[test]
    fn an_entry_whose_field_holds_the_teams_lead_leaves_the_lead_alone() {
        let (mut world, host, team) = host_led_by_the_second();
        place_field(&mut world, &team, &[team[0], team[1]], team[0]);

        lead_with_the_entry(&mut world, host);

        assert_eq!(world.get::<ActiveTeam>(host).unwrap().current, team[1]);
    }
}
