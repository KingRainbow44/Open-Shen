use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table};
use open_shen_player_core::item;
use open_shen_types::{ConfigId, EntityId, ItemId, LifeState, SceneId, SceneType, Uid, Vec3};
use open_shen_world_combat::Life;
use open_shen_world_group::event::PlayerActionMarked;
use open_shen_world_group::group::Group;
use open_shen_world_scene::enter::{
    ScenePresence, TransferDest, TransferReason, begin_transfer, is_entering,
};
use open_shen_world_scene::entity::Transform;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::movement::set_last_valid;
use open_shen_world_scene::scene::{SceneLayouts, SceneRoot, players_in_scene, scene_entity};
use open_shen_world_scene::team::entities::TeamEntity;
use open_shen_world_scene::team::{OnField, current_avatar};
use open_shen_world_scene::world::{WorldMode, WorldState, owned_world};
use tracing::{debug, trace};

use super::entity::own_member;
use super::scene::frame_scene_id;
use super::{bad, owner_player};
use crate::bind::{OrZero, bind};
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "MarkPlayerAction", mark_player_action)?;
    bind(lua, lib, "MarkGroupLuaAction", mark_action)?;
    bind(lua, lib, "GetPlayerItemNum", get_player_item_num)?;
    bind(lua, lib, "IsPlayerTransmittable", is_player_transmittable)?;
    bind(lua, lib, "IsPlayerAllAvatarDie", is_player_all_avatar_die)?;
    bind(lua, lib, "GetPlayerVehicleType", get_player_vehicle_type)?;
    bind(lua, lib, "UpdatePlayerValidPos", update_player_valid_pos)?;
    bind(lua, lib, "TransPlayerToPos", trans_player_to_pos)?;
    bind(lua, lib, "MovePlayerToPos", trans_player_to_pos)?;
    bind(
        lua,
        lib,
        "GetAvatarEntityIdByUid",
        get_avatar_entity_id_by_uid,
    )?;
    bind(lua, lib, "GetTeamEntityIdByUid", get_team_entity_id_by_uid)?;
    bind(
        lua,
        lib,
        "GetUidByAvatarEntityId",
        get_uid_by_avatar_entity_id,
    )?;
    bind(lua, lib, "GetUidByTeamEntityId", get_uid_by_team_entity_id)?;
    bind(lua, lib, "GetTeamUidByEntityId", get_uid_by_team_entity_id)?;
    bind(lua, lib, "CheckIsInMpMode", check_is_in_mp_mode)?;
    bind(lua, lib, "GetSurroundUidList", get_surround_uid_list)
}

/// Official `findOnlinePlayer`: a player anywhere in this world, not only the frame's scene.
fn get_avatar_entity_id_by_uid(cx: &mut ScriptCx, uid: u32) -> Result<OrZero, ScriptError> {
    let id = cx
        .world
        .resource::<PlayerIndex>()
        .get(Uid(uid))
        .and_then(|player| current_avatar(cx.world, player))
        .and_then(|avatar| cx.entity_id(avatar));
    Ok(raw_or_zero(id))
}

fn get_team_entity_id_by_uid(cx: &mut ScriptCx, uid: u32) -> Result<OrZero, ScriptError> {
    let world: &World = cx.world;
    let scene = cx.frame.scene;
    if scene_player(cx, uid).is_none() {
        return Ok(OrZero(0));
    }
    let Some(mut teams) = world.try_query::<(&TeamEntity, &InScene)>() else {
        return Ok(OrZero(0));
    };
    let id = teams
        .iter(world)
        .find(|(team, in_scene)| team.owner == Uid(uid) && in_scene.scene == scene)
        .map(|(_, in_scene)| in_scene.id);

    Ok(raw_or_zero(id))
}

/// Official `SceneTeam::foreachAvatar`: any on-field avatar of the frame's scene.
fn get_uid_by_avatar_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<OrZero, ScriptError> {
    let uid = cx
        .scene_entity(EntityId::from_raw(entity_id))
        .filter(|avatar| cx.world.get::<OnField>(*avatar).is_some())
        .and_then(|avatar| owner_of(cx.world, avatar))
        .map(|(_, uid)| uid);
    Ok(OrZero(uid.map_or(0, |uid| uid.0.into())))
}

/// Also `GetTeamUidByEntityId`, recovered by name: its one live call passes nil.
fn get_uid_by_team_entity_id(cx: &mut ScriptCx, entity_id: u32) -> Result<OrZero, ScriptError> {
    let uid = cx
        .scene_entity(EntityId::from_raw(entity_id))
        .and_then(|team| cx.world.get::<TeamEntity>(team))
        .map(|team| team.owner)
        .filter(|owner| scene_player(cx, owner.0).is_some());
    Ok(OrZero(uid.map_or(0, |uid| uid.0.into())))
}

fn raw_or_zero(id: Option<EntityId>) -> OrZero {
    OrZero(id.map_or(0, |id| id.raw().into()))
}

/// Official `Scene::isInMpMode` is the world's flag; a matched dungeon world is not built.
fn check_is_in_mp_mode(cx: &mut ScriptCx, (): ()) -> Result<bool, ScriptError> {
    Ok(cx.world.resource::<WorldState>().mode == WorldMode::Multi)
}

/// Official: players of the frame's scene whose current avatar is closer than `radius`.
fn get_surround_uid_list(
    cx: &mut ScriptCx,
    (config_id, radius): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let center = own_member(cx, ConfigId(config_id))
        .and_then(|member| cx.world.get::<Transform>(member))
        .ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id: ConfigId(config_id),
        })?
        .pos;
    let index = cx.world.resource::<PlayerIndex>();
    let near = |uid: &Uid| {
        index
            .get(*uid)
            .and_then(|player| current_avatar(cx.world, player))
            .and_then(|avatar| cx.world.get::<Transform>(avatar))
            .is_some_and(|at| at.pos.distance(center) < radius as f32)
    };

    Ok(players_in_scene(cx.world, cx.frame.scene)
        .into_iter()
        .filter(near)
        .map(|uid| uid.0)
        .collect())
}

/// Official `Scene::findPlayer`: an online player standing in the frame's scene.
pub(super) fn scene_player(cx: &ScriptCx, uid: u32) -> Option<Entity> {
    let player = cx.world.resource::<PlayerIndex>().get(Uid(uid))?;
    let presence = cx.world.get::<ScenePresence>(player)?;
    (presence.scene == cx.frame.scene).then_some(player)
}

/// Official: true for a player not in the scene, else whether no scene team avatar lives.
fn is_player_all_avatar_die(cx: &mut ScriptCx, uid: u32) -> Result<bool, ScriptError> {
    let Some(player) = scene_player(cx, uid) else {
        return Ok(true);
    };
    let world: &World = cx.world;
    let Some(mut avatars) = world.try_query::<(Entity, &OnField)>() else {
        return Ok(true);
    };
    // An avatar before its first react pass has no `Life` yet and counts as alive.
    let alive = avatars.iter(world).any(|(avatar, _)| {
        owner_of(world, avatar).is_some_and(|(owner, _)| owner == player)
            && world
                .get::<Life>(avatar)
                .is_none_or(|life| life.state == LifeState::Alive)
    });

    Ok(!alive)
}

/// Official `getCurVehicleType` is 0 off a vehicle, and no vehicle is built yet.
fn get_player_vehicle_type(cx: &mut ScriptCx, uid: u32) -> Result<i64, ScriptError> {
    scene_player(cx, uid)
        .map(|_| 0)
        .ok_or(ScriptError::NoPlayer(Uid(uid)))
}

/// Official: up to four players of the frame's scene, the n-th to the n-th spot around `pos`.
fn trans_player_to_pos(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let scene_id = trans_scene(cx, &params)?;
    let uids: Vec<u32> = params
        .get("uid_list")
        .map_err(|error| bad("uid_list", &error))?;
    let pos = vector(&params, "pos").ok_or_else(|| ScriptError::BadArgument {
        name: "pos",
        message: "missing".into(),
    })?;
    if uids.is_empty() || uids.len() > SPOTS {
        return Err(ScriptError::BadArgument {
            name: "uid_list",
            message: format!("{} uids, not 1 to {SPOTS}", uids.len()),
        });
    }

    let radius = match params.get::<Option<u32>>("radius") {
        Ok(Some(radius)) if radius != 0 => radius as f32,
        _ => 1.0,
    };
    let rot = vector(&params, "rot").unwrap_or_default();
    let skip_ui = params.get::<Option<bool>>("is_skip_ui").ok().flatten();
    let reason = match skip_ui {
        Some(true) => TransferReason::LuaSkipUi,
        _ => TransferReason::Lua,
    };

    let spots = spots_around(pos, radius);
    let layout = cx
        .world
        .resource::<SceneLayouts>()
        .0
        .get(&scene_id)
        .copied();
    if !spots
        .iter()
        .all(|spot| layout.is_some_and(|layout| layout.contains(*spot)))
    {
        return Err(ScriptError::BadArgument {
            name: "pos",
            message: format!("{pos:?} with radius {radius} leaves scene {scene_id}"),
        });
    }

    for (uid, spot) in uids.into_iter().zip(spots) {
        let Some(player) = scene_player(cx, uid) else {
            continue;
        };
        let dest = TransferDest::Pos {
            scene_id,
            pos: spot,
            rot: Some(rot),
        };
        if let Err(retcode) = begin_transfer(cx.world, player, dest, reason) {
            debug!("player {uid} not moved to {spot:?}: {retcode:?}");
        }
    }

    Ok(0)
}

const SPOTS: usize = 4;

/// Official order: plus x, plus z, minus x, minus z.
pub(super) fn spots_around(pos: Vec3, radius: f32) -> [Vec3; SPOTS] {
    [
        Vec3::new(pos.x + radius, pos.y, pos.z),
        Vec3::new(pos.x, pos.y, pos.z + radius),
        Vec3::new(pos.x - radius, pos.y, pos.z),
        Vec3::new(pos.x, pos.y, pos.z - radius),
    ]
}

/// 0 is the frame's scene; another needs a big world frame and a world or room this world holds.
fn trans_scene(cx: &ScriptCx, params: &Table) -> Result<SceneId, ScriptError> {
    let here = frame_scene_id(cx)?;
    let scene_id = params.get::<Option<u32>>("scene_id").ok().flatten();
    let scene_id = match scene_id {
        None | Some(0) => return Ok(here),
        Some(id) if id == here.0 => return Ok(here),
        Some(id) => SceneId(id),
    };
    let big_world = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .is_some_and(|root| root.kind == SceneKind::BigWorld);
    if !big_world {
        return Err(ScriptError::BadArgument {
            name: "scene_id",
            message: format!("{scene_id} from outside the big world"),
        });
    }
    owner_player(cx)?;
    let personal = cx
        .world
        .resource::<GameData>()
        .0
        .scene()
        .scenes
        .get(scene_id)
        .is_some_and(|row| matches!(row.scene_type, SceneType::World | SceneType::Room));
    let known = scene_entity(cx.world, scene_id).is_some()
        || cx.world.resource::<WorldState>().main_scene == Some(scene_id)
        || owned_world(cx.world).is_some_and(|owned| owned.scenes.contains_key(&scene_id));
    if !personal || !known {
        return Err(ScriptError::BadArgument {
            name: "scene_id",
            message: format!("{scene_id} is not in this world"),
        });
    }

    Ok(scene_id)
}

/// `{x, y, z}` with every axis; anything less reads as absent.
pub(super) fn vector(params: &Table, key: &str) -> Option<Vec3> {
    let xyz: Table = params.get::<Option<Table>>(key).ok().flatten()?;
    let axis = |name: &str| xyz.get::<Option<f32>>(name).ok().flatten();
    Some(Vec3::new(axis("x")?, axis("y")?, axis("z")?))
}

/// Official -1s: no `uid`, `pos` or `rot`, a player away or in transfer, or a bad position.
fn update_player_valid_pos(cx: &mut ScriptCx, table: Table) -> Result<i64, ScriptError> {
    let missing = |name| ScriptError::BadArgument {
        name,
        message: "missing".into(),
    };
    let number = |table: &Table, name| {
        let value: Option<f32> = table.get(name).ok().flatten();
        value.ok_or_else(|| missing(name))
    };
    let vector = |name| {
        let xyz: Table = table
            .get(name)
            .ok()
            .flatten()
            .ok_or_else(|| missing(name))?;
        Ok::<_, ScriptError>(Vec3::new(
            number(&xyz, "x")?,
            number(&xyz, "y")?,
            number(&xyz, "z")?,
        ))
    };
    let uid: Option<u32> = table.get("uid").ok().flatten();
    let uid = uid.ok_or_else(|| missing("uid"))?;
    let player = scene_player(cx, uid).ok_or(ScriptError::NoPlayer(Uid(uid)))?;
    if is_entering(cx.world, player) {
        return Err(ScriptError::NoPlayer(Uid(uid)));
    }
    let (pos, rot) = (vector("pos")?, vector("rot")?);
    if !set_last_valid(cx.world, player, cx.frame.scene, pos, rot) {
        return Err(ScriptError::BadArgument {
            name: "pos",
            message: format!("{pos:?} or {rot:?} is not valid in this scene"),
        });
    }

    Ok(0)
}

/// Official: the player is in the frame's scene and has no transfer under way.
fn is_player_transmittable(cx: &mut ScriptCx, uid: u32) -> Result<bool, ScriptError> {
    let Some(player) = cx.world.resource::<PlayerIndex>().get(Uid(uid)) else {
        return Ok(false);
    };
    let in_scene = cx
        .world
        .get::<ScenePresence>(player)
        .is_some_and(|presence| presence.scene == cx.frame.scene);

    Ok(in_scene && !is_entering(cx.world, player))
}

/// Official -1s: a player who is not online here, or an id in no item table.
fn get_player_item_num(cx: &mut ScriptCx, (uid, item_id): (u32, u32)) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    let item_id = ItemId(item_id);
    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))?;
    if !is_item(cx.world, item_id) {
        return Err(ScriptError::NoItem(item_id));
    }

    Ok(item::count(cx.world, player, item_id).into())
}

/// Official `ItemExcelConfigMgr::findItemConfig`: materials, weapons, reliquaries and furniture.
fn is_item(world: &World, id: ItemId) -> bool {
    let pack = &world.resource::<GameData>().0;
    let item = pack.item();
    item.materials.contains(id)
        || pack.weapon().weapons.contains(id)
        || item.reliquaries.contains(id)
        || item.furniture.contains(id)
}

/// Official `MarkPlayerAction`: the scene owner's group notify watchers get the action.
fn mark_player_action(
    cx: &mut ScriptCx,
    (param1, param2, param3): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    owner_player(cx)?;
    let group = cx.group()?;
    let area_id = cx
        .world
        .get::<Group>(group)
        .and_then(|group| group.entry.area)
        .unwrap_or(0);

    let marked = PlayerActionMarked {
        uid: cx.frame.owner_uid,
        group_id: cx.frame.group_id,
        area_id,
        params: [param1, param2, param3],
    };
    emit(cx.world, marked);

    Ok(0)
}

/// Official telemetry only.
fn mark_action(cx: &mut ScriptCx, args: MultiValue) -> Result<i64, ScriptError> {
    trace!("group {} marked an action: {args:?}", cx.frame.group_id);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::*;
    use open_shen_lua::ScriptEvent;
    use open_shen_resources::{SceneRow, SceneTables, Table as ResourceTable};
    use open_shen_types::{LifeState, SceneId, SceneType, Uid, Vec3};
    use open_shen_world_combat::Life;
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::group::Group;
    use open_shen_world_scene::enter::{Entering, LeavingWorld, ScenePresence, TransferReason};
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::kind::SceneKind;
    use open_shen_world_scene::location::PlayerLocation;
    use open_shen_world_scene::movement::place_player;
    use open_shen_world_scene::scene::{SceneLayouts, SceneRoot, get_or_spawn_scene_of_kind};
    use open_shen_world_scene::world::{OwnedScene, WorldMode, WorldState, owned_world_mut};

    use crate::testing::{Harness, OWNER, group_script};

    /// The owner and guest `Uid(2)` in the frame's scene run `call` once; the log.
    fn transfer(call: &str, kind: SceneKind) -> (Harness, Vec<String>) {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        harness.enter_guest(GUEST);
        harness
            .world
            .get_mut::<SceneRoot>(harness.scene)
            .unwrap()
            .kind = kind;

        harness.notify(group);

        let log = harness.log();
        (harness, log)
    }

    const GUEST: Uid = Uid(2);

    fn entering(harness: &Harness, uid: Uid) -> Option<Entering> {
        let player = harness.world.resource::<PlayerIndex>().get(uid)?;
        harness.world.get::<Entering>(player).copied()
    }

    #[test]
    fn trans_player_to_pos_spreads_the_players_around_the_position() {
        let (harness, log) = transfer(
            "Record(context, ScriptLib.TransPlayerToPos(context, { uid_list = { 1, 2, 3 }, \
             pos = { x = 100, y = 5, z = 100 }, radius = 2, rot = { x = 0, y = 90, z = 0 }, \
             is_skip_ui = true }))",
            SceneKind::BigWorld,
        );

        assert_eq!(log, ["7 0"]);
        let owner = entering(&harness, OWNER).unwrap();
        assert_eq!(owner.dest.pos, Vec3::new(102.0, 5.0, 100.0));
        assert_eq!(owner.dest.rot, Vec3::new(0.0, 90.0, 0.0));
        assert_eq!(owner.reason, TransferReason::LuaSkipUi);
        let guest = entering(&harness, GUEST).unwrap();
        assert_eq!(guest.dest.pos, Vec3::new(100.0, 5.0, 102.0));
    }

    #[test]
    fn move_player_to_pos_reads_radius_one_and_the_lua_reason_by_default() {
        let (harness, log) = transfer(
            "Record(context, ScriptLib.MovePlayerToPos(context, { uid_list = { 2, 1 }, \
             pos = { x = 100, y = 5, z = 100 } }))",
            SceneKind::BigWorld,
        );

        assert_eq!(log, ["7 0"]);
        let guest = entering(&harness, GUEST).unwrap();
        assert_eq!(guest.dest.pos, Vec3::new(101.0, 5.0, 100.0));
        assert_eq!(guest.dest.rot, Vec3::ZERO);
        assert_eq!(guest.reason, TransferReason::Lua);
        let owner = entering(&harness, OWNER).unwrap();
        assert_eq!(owner.dest.pos, Vec3::new(100.0, 5.0, 101.0));
    }

    #[test]
    fn trans_player_to_pos_refuses_bad_lists_and_positions_outside_the_scene() {
        let call = |params: &str| {
            format!("Record(context, ScriptLib.TransPlayerToPos(context, {{ {params} }}))")
        };
        let pos = "pos = { x = 100, y = 5, z = 100 }";
        let calls = [
            call(&format!("uid_list = {{}}, {pos}")),
            call(&format!("uid_list = {{ 1, 1, 1, 1, 1 }}, {pos}")),
            call("uid_list = { 1 }"),
            call("uid_list = { 1 }, pos = { x = 1, y = 5, z = 100 }, radius = 2"),
            call(&format!("uid_list = {{ 1 }}, {pos}, scene_id = 5")),
        ];

        let (harness, log) = transfer(&calls.join("\n"), SceneKind::Dungeon);

        assert_eq!(log, ["7 -1", "7 -1", "7 -1", "7 -1", "7 -1"]);
        assert!(entering(&harness, OWNER).is_none());
    }

    /// Group 7 in scene 3 sends the owner to scene 5 once `setup` has run; the log.
    fn trans_to_scene_5(scene_5: SceneType, setup: fn(&mut Harness)) -> (Harness, Vec<String>) {
        let call = "Record(context, ScriptLib.TransPlayerToPos(context, { uid_list = { 1 }, \
                    pos = { x = 100, y = 5, z = 100 }, scene_id = 5 }))";
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let scene_row = |id, scene_type| SceneRow {
            id: SceneId(id),
            scene_type,
            ..SceneRow::default()
        };
        let scenes = vec![scene_row(3, SceneType::World), scene_row(5, scene_5)];
        harness.set_scene_tables(SceneTables {
            scenes: ResourceTable::from_rows("SceneExcelConfigData.json", scenes).unwrap(),
            ..SceneTables::default()
        });
        let layout = harness.world.resource::<SceneLayouts>().0[&SceneId(3)];
        let layouts = [(SceneId(3), layout), (SceneId(5), layout)];
        harness
            .world
            .insert_resource(SceneLayouts(Arc::new(layouts.into())));
        setup(&mut harness);

        harness.notify(group);

        let log = harness.log();
        (harness, log)
    }

    #[test]
    fn trans_player_to_pos_needs_another_scene_already_in_this_world() {
        let spawned: fn(&mut Harness) = |harness| {
            get_or_spawn_scene_of_kind(&mut harness.world, SceneId(5), SceneKind::BigWorld)
                .unwrap();
        };
        let saved: fn(&mut Harness) = |harness| {
            let mut owned = owned_world_mut(&mut harness.world).unwrap();
            owned.scenes.insert(SceneId(5), OwnedScene::default());
        };
        let main: fn(&mut Harness) = |harness| {
            harness.world.resource_mut::<WorldState>().main_scene = Some(SceneId(5));
        };
        let dungeon: fn(&mut Harness) = |harness| {
            get_or_spawn_scene_of_kind(&mut harness.world, SceneId(5), SceneKind::Dungeon).unwrap();
        };

        let (harness, unknown) = trans_to_scene_5(SceneType::World, |_| {});
        assert_eq!(unknown, ["7 -1"]);
        assert!(entering(&harness, OWNER).is_none());
        for setup in [spawned, saved, main] {
            let (harness, log) = trans_to_scene_5(SceneType::World, setup);
            assert_eq!(log, ["7 0"]);
            let owner = entering(&harness, OWNER).unwrap();
            assert_eq!(owner.dest.scene_id, SceneId(5));
        }
        let (harness, in_dungeon) = trans_to_scene_5(SceneType::Dungeon, dungeon);
        assert_eq!(in_dungeon, ["7 -1"]);
        assert!(entering(&harness, OWNER).is_none());
    }

    #[test]
    fn a_player_in_the_scene_is_transmittable_until_a_transfer_starts() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!(
                "function action_call(context, evt)\n\
                 Record(context, ScriptLib.IsPlayerTransmittable(context, {owner}))\n\
                 Record(context, ScriptLib.IsPlayerTransmittable(context, 99))\n\
                 end",
                owner = OWNER.0
            ),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.enter_owner();
        harness.notify(group);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.entity_mut(owner).insert(LeavingWorld);
        harness.notify(group);

        assert_eq!(
            harness.log(),
            [
                "7 false", "7 false", "7 true", "7 false", "7 false", "7 false"
            ]
        );
    }

    #[test]
    fn get_player_item_num_is_minus_one_for_an_absent_player_or_an_item_in_no_table() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!(
                "function action_call(context, evt)\n\
                 Record(context, ScriptLib.GetPlayerItemNum(context, {owner}, 202))\n\
                 Record(context, ScriptLib.GetPlayerItemNum(context, 99, 202))\n\
                 Record(context, ScriptLib.GetPlayerItemNum(context, {owner}, 999999))\n\
                 end",
                owner = OWNER.0
            ),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 0", "7 -1", "7 -1"]);
    }

    fn calls(body: &str) -> String {
        group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{body}\nend"),
        )
    }

    #[test]
    fn all_avatars_are_dead_for_a_player_away_or_with_no_living_scene_avatar() {
        let script = calls(&format!(
            "Record(context, ScriptLib.IsPlayerAllAvatarDie(context, {owner}))\n\
             Record(context, ScriptLib.IsPlayerAllAvatarDie(context, 99))",
            owner = OWNER.0
        ));
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.enter_owner();
        let avatar = harness.avatar(Vec3::new(10.0, 0.0, 10.0));
        harness.notify(group);
        harness.world.entity_mut(avatar).insert(Life {
            state: LifeState::Dead,
            ..Life::ALIVE
        });
        harness.notify(group);

        assert_eq!(
            harness.log(),
            ["7 true", "7 true", "7 false", "7 true", "7 true", "7 true"]
        );
    }

    #[test]
    fn a_player_in_the_scene_rides_no_vehicle() {
        let script = calls(&format!(
            "Record(context, ScriptLib.GetPlayerVehicleType(context, {owner}))\n\
             Record(context, ScriptLib.GetPlayerVehicleType(context, 99))",
            owner = OWNER.0
        ));
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.enter_owner();
        harness.notify(group);

        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 0", "7 -1"]);
    }

    fn entity_id(harness: &Harness, entity: Entity) -> String {
        format!(
            "7 {}",
            harness.world.get::<InScene>(entity).unwrap().id.raw()
        )
    }

    #[test]
    fn uid_and_entity_getters_map_avatars_and_team_entities_both_ways() {
        let script = calls(
            "local avatar = ScriptLib.GetAvatarEntityIdByUid(context, 2)\n\
             local team = ScriptLib.GetTeamEntityIdByUid(context, 2)\n\
             Record(context, avatar)\n\
             Record(context, team)\n\
             Record(context, ScriptLib.GetUidByAvatarEntityId(context, avatar))\n\
             Record(context, ScriptLib.GetUidByTeamEntityId(context, team))\n\
             Record(context, ScriptLib.GetTeamUidByEntityId(context, team))\n\
             Record(context, ScriptLib.GetUidByAvatarEntityId(context, team))\n\
             Record(context, ScriptLib.GetUidByTeamEntityId(context, avatar))\n\
             Record(context, ScriptLib.GetAvatarEntityIdByUid(context, 99))\n\
             Record(context, ScriptLib.GetTeamEntityIdByUid(context, 99))\n\
             Record(context, ScriptLib.GetTeamUidByEntityId(context, entity_id))",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        harness.enter_guest(GUEST);
        harness.avatar(Vec3::ZERO);
        let avatar = harness.avatar_of(GUEST, Vec3::ZERO);
        harness.team_of(OWNER);
        let team = harness.team_of(GUEST);
        harness.notify(group);

        let (avatar, team) = (entity_id(&harness, avatar), entity_id(&harness, team));
        assert_eq!(
            harness.log(),
            [
                avatar.as_str(),
                team.as_str(),
                "7 2",
                "7 2",
                "7 2",
                "7 0",
                "7 0",
                "7 0",
                "7 0",
                "7 0"
            ]
        );
    }

    #[test]
    fn the_team_entity_getters_need_the_player_in_the_frames_scene() {
        let script = calls(
            "Record(context, ScriptLib.GetTeamEntityIdByUid(context, 2))\n\
             Record(context, ScriptLib.GetUidByTeamEntityId(context, evt.param1))\n\
             Record(context, ScriptLib.GetAvatarEntityIdByUid(context, 2))",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        let guest = harness.enter_guest(GUEST);
        let avatar = harness.avatar_of(GUEST, Vec3::ZERO);
        let team = harness.team_of(GUEST);
        let team_id = harness.world.get::<InScene>(team).unwrap().id.raw();
        let evt = ScriptEvent {
            param1: team_id.into(),
            ..ScriptEvent::default()
        };
        harness.raise(group, EventType::LuaNotify, evt.clone());
        harness.world.entity_mut(guest).remove::<ScenePresence>();
        harness.raise(group, EventType::LuaNotify, evt);

        let (avatar, team) = (entity_id(&harness, avatar), entity_id(&harness, team));
        assert_eq!(
            harness.log(),
            [
                team.as_str(),
                "7 2",
                avatar.as_str(),
                "7 0",
                "7 0",
                avatar.as_str()
            ]
        );
    }

    #[test]
    fn mark_player_action_tells_the_owner_with_the_group_s_block_area() {
        let script = calls(
            "Record(context, ScriptLib.MarkPlayerAction(context, 2005, 3, 1))\n\
             Record(context, ScriptLib.MarkGroupLuaAction(context, \"a\", \"b\", {}))",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.world.get_mut::<Group>(group).unwrap().entry.area = Some(5);

        harness.notify(group);

        assert_eq!(harness.log(), ["7 0", "7 0", "marked 1 7 5 [2005, 3, 1]"]);
    }

    #[test]
    fn mark_player_action_names_area_0_for_a_group_without_one() {
        let script = calls("ScriptLib.MarkPlayerAction(context, 1, 2, 3)");
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);

        harness.notify(group);

        assert_eq!(harness.log(), ["marked 1 7 0 [1, 2, 3]"]);
    }

    #[test]
    fn check_is_in_mp_mode_follows_the_world_mode() {
        let script = calls("Record(context, ScriptLib.CheckIsInMpMode(context))");
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        harness.world.resource_mut::<WorldState>().mode = WorldMode::Multi;
        harness.notify(group);

        assert_eq!(harness.log(), ["7 false", "7 true"]);
    }

    #[test]
    fn get_surround_uid_list_lists_the_players_whose_avatar_is_within_the_radius() {
        let surround = |config_id: u32, radius: u32| {
            format!(
                "Record(context, table.concat(\
                 ScriptLib.GetSurroundUidList(context, {config_id}, {radius}), \",\"))"
            )
        };
        let body = [surround(1, 10), surround(1, 11), surround(9, 50)].join("\n");
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!(
                "gadgets = {{ {{ config_id = 1, gadget_id = 1, pos = {{ x = 150, y = 0, z = 150 }}, \
                 level = 1 }} }}\nfunction action_call(context, evt)\n{body}\nend"
            ),
        )
        .replace("{ triggers = {", "{ gadgets = { 1 }, triggers = {");
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        harness.enter_guest(GUEST);
        harness.enter_guest(Uid(3));
        harness.avatar(Vec3::new(155.0, 0.0, 150.0));
        harness.avatar_of(GUEST, Vec3::new(150.0, 6.0, 158.0));
        harness.notify(group);

        assert_eq!(harness.log(), ["7 1", "7 1,2", "7 "]);
    }

    #[test]
    fn update_player_valid_pos_writes_a_valid_position_and_refuses_the_rest() {
        let call = |uid: u32, pos: &str, rot: &str| {
            format!(
                "Record(context, ScriptLib.UpdatePlayerValidPos(context, \
                 {{ uid = {uid}, pos = {pos}, rot = {rot} }}))"
            )
        };
        let inside = "{ x = 5, y = 1, z = 6 }";
        let turned = "{ x = 0, y = 90, z = 0 }";
        let script = calls(
            &[
                call(OWNER.0, inside, turned),
                call(99, inside, turned),
                call(OWNER.0, "{ x = -5, y = 1, z = 6 }", turned),
                call(OWNER.0, inside, "{ x = 0, y = 400, z = 0 }"),
                call(OWNER.0, "{ x = 5, y = 1 }", turned),
                format!(
                    "Record(context, ScriptLib.UpdatePlayerValidPos(context, \
                     {{ uid = {}, pos = {inside} }}))",
                    OWNER.0
                ),
            ]
            .join("\n"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.enter_owner();
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        let scene = harness.scene;
        place_player(&mut harness.world, owner, scene, Vec3::ZERO, Vec3::ZERO);
        harness.notify(group);

        assert_eq!(
            harness.log(),
            ["7 0", "7 -1", "7 -1", "7 -1", "7 -1", "7 -1"]
        );
        let location = harness.world.get::<PlayerLocation>(owner).unwrap();
        assert_eq!(
            (location.last_valid_pos, location.last_valid_rot),
            (Vec3::new(5.0, 1.0, 6.0), Vec3::new(0.0, 90.0, 0.0))
        );
    }
}
