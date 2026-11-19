use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table};
use open_shen_player_core::item;
use open_shen_types::{ItemId, LifeState, Uid, Vec3};
use open_shen_world_combat::Life;
use open_shen_world_scene::enter::{ScenePresence, is_entering};
use open_shen_world_scene::movement::set_last_valid;
use open_shen_world_scene::team::OnField;
use tracing::trace;

use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;

pub(super) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "MarkPlayerAction", mark_action)?;
    bind(lua, lib, "MarkGroupLuaAction", mark_action)?;
    bind(lua, lib, "GetPlayerItemNum", get_player_item_num)?;
    bind(lua, lib, "IsPlayerTransmittable", is_player_transmittable)?;
    bind(lua, lib, "IsPlayerAllAvatarDie", is_player_all_avatar_die)?;
    bind(lua, lib, "GetPlayerVehicleType", get_player_vehicle_type)?;
    bind(lua, lib, "UpdatePlayerValidPos", update_player_valid_pos)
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

/// Official telemetry only.
fn mark_action(cx: &mut ScriptCx, args: MultiValue) -> Result<i64, ScriptError> {
    trace!("group {} marked an action: {args:?}", cx.frame.group_id);
    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_types::{LifeState, Vec3};
    use open_shen_world_combat::Life;
    use open_shen_world_scene::enter::LeavingWorld;
    use open_shen_world_scene::location::PlayerLocation;
    use open_shen_world_scene::movement::place_player;

    use crate::testing::{Harness, OWNER, group_script};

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
