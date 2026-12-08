use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::open_world::regional_play::death_zone::{self, Switch};
use open_shen_feature_exploration::open_world::regional_play::{self, VarRefused};
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_resources::RegionalPlayVarType;
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::Uid;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_active_group;
use open_shen_world_scene::enter::ScenePresence;

use crate::owner::scene_owner;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddRegionalPlayVarValue", add_var)?;
    bind(lua, lib, "ChangeDeathZone", change_death_zone)?;
    bind(lua, lib, "GetDeathZoneStatus", death_zone_status)?;
    bind(lua, lib, "GetRegionalPlayVarValue", var_value)?;
    bind(lua, lib, "SetDarkPressureLevel", set_dark_pressure_level)?;

    bind(lua, lib, "SetRegionalPlayVarValue", set_var)
}

fn death_zone_status(cx: &mut ScriptCx, death_zone_id: u32) -> Result<i64, ScriptError> {
    let (zone_id, owner) = zone_and_owner(cx, death_zone_id)?;
    let is_open = death_zone::is_open(cx.world, owner, zone_id).ok_or_else(|| unheld(zone_id))?;

    Ok(is_open.into())
}

/// Switches a death zone open or closed.
///
/// A nil or non-table param, or one without `is_open`, does nothing and returns 0.
/// A non-boolean `is_open` is an error.
fn change_death_zone(
    cx: &mut ScriptCx,
    (death_zone_id, param): (u32, Value),
) -> Result<i64, ScriptError> {
    let (zone_id, owner) = zone_and_owner(cx, death_zone_id)?;

    let is_open = match param {
        Value::Table(param) => param.get::<Value>("is_open").unwrap_or(Value::Nil),
        _ => Value::Nil,
    };
    let is_open = match is_open {
        Value::Nil => return Ok(0),
        Value::Boolean(is_open) => is_open,
        other => {
            return Err(ScriptError::BadArgument {
                name: "is_open",
                message: format!("a {} is no boolean", other.type_name()),
            });
        }
    };

    let switched = death_zone::set_switch(cx.world, owner, zone_id, is_open);
    match switched.ok_or_else(|| unheld(zone_id))? {
        Switch::Changed => raise_status_change(cx, zone_id, is_open),
        Switch::Unchanged => {}
    }

    Ok(0)
}

/// The zone and the scene owner.
///
/// Id 0 means the zone of the frame's group.
fn zone_and_owner(cx: &ScriptCx, death_zone_id: u32) -> Result<(u32, Entity), ScriptError> {
    let zone_id = match death_zone_id {
        0 => group_zone(cx)?,
        id => id,
    };
    let owner = scene_owner(cx)?;

    Ok((zone_id, owner))
}

fn group_zone(cx: &ScriptCx) -> Result<u32, ScriptError> {
    cx.group()?;
    let group_id = cx.frame.group_id;

    death_zone::zone_of_group(cx.world, group_id).ok_or_else(|| ScriptError::BadArgument {
        name: "death_zone_id",
        message: format!("0, and group {group_id} is in no death zone's group list"),
    })
}

fn unheld(zone_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "death_zone_id",
        message: format!("{zone_id} is in no death zone config or not in the owner's map"),
    }
}

/// Raises the status change event in each active group the zone lists, from the owner.
fn raise_status_change(cx: &mut ScriptCx, zone_id: u32, is_open: bool) {
    let groups = death_zone::with_configs(cx.world, |configs| {
        let zone = configs.get(zone_id);
        zone.map(|zone| zone.group_list.clone())
    });
    let Some(groups) = groups else {
        return;
    };

    for group_id in groups {
        let Some(group) = find_active_group(cx.world, cx.frame.scene, group_id) else {
            continue;
        };
        let evt = ScriptEvent {
            param1: zone_id.into(),
            param2: is_open.into(),
            uid: Some(cx.frame.owner_uid),
            ..ScriptEvent::default()
        };
        let event = GroupEvent::new(
            EventType::DeathZoneStatusChange,
            GroupTarget::Group(group),
            evt,
        );
        raise_now(cx.world, event);
    }
}

/// Reads an online player's var.
///
/// An offline uid or an unknown var reads 0.0.
fn var_value(cx: &mut ScriptCx, (uid, var_type): (u32, u32)) -> Result<f32, ScriptError> {
    let player = cx.world.resource::<PlayerIndex>().get(Uid(uid));
    let var = RegionalPlayVarType::from_id(var_type);
    let value = player.zip(var).map_or(0.0, |(player, var)| {
        regional_play::var_value(cx.world, player, var)
    });

    Ok(value)
}

fn set_var(cx: &mut ScriptCx, (uid, var_type, value): (u32, u32, f32)) -> Result<i64, ScriptError> {
    let (player, var) = player_and_var(cx, uid, var_type)?;
    let set = regional_play::set_var(cx.world, player, var, value);
    set.map_err(|refused| refused_var(var_type, refused))?;

    Ok(0)
}

/// Adds to the var, so a negative value subtracts.
///
/// 0 is refused.
fn add_var(cx: &mut ScriptCx, (uid, var_type, value): (u32, u32, f32)) -> Result<i64, ScriptError> {
    let (player, var) = player_and_var(cx, uid, var_type)?;
    let added = regional_play::add_var(cx.world, player, var, value);
    added.map_err(|refused| refused_var(var_type, refused))?;

    Ok(0)
}

fn player_and_var(
    cx: &ScriptCx,
    uid: u32,
    var_type: u32,
) -> Result<(Entity, RegionalPlayVarType), ScriptError> {
    let player = cx.world.resource::<PlayerIndex>().get(Uid(uid));
    let player = player.ok_or(ScriptError::NoPlayer(Uid(uid)))?;
    let var = RegionalPlayVarType::from_id(var_type).ok_or_else(|| ScriptError::BadArgument {
        name: "var_type",
        message: format!("{var_type} is no regional play var"),
    })?;

    Ok((player, var))
}

fn refused_var(var_type: u32, refused: VarRefused) -> ScriptError {
    ScriptError::BadArgument {
        name: "var_type",
        message: format!("regional play var {var_type} refused: {refused:?}"),
    }
}

/// Sets the level for the frame's player, whose last play must be Michiae Matsuri's.
fn set_dark_pressure_level(cx: &mut ScriptCx, level: u32) -> Result<i64, ScriptError> {
    let uid = cx.frame.uid.ok_or(ScriptError::NoPlayer(Uid(0)))?;
    let player = scene_player(cx, uid)?;

    let set = regional_play::set_dark_pressure_level(cx.world, player, level);
    set.map_err(|refused| ScriptError::BadArgument {
        name: "level",
        message: format!("dark pressure level {level} refused: {refused:?}"),
    })?;

    Ok(0)
}

/// Finds a player only while standing in the frame's scene.
fn scene_player(cx: &ScriptCx, uid: Uid) -> Result<Entity, ScriptError> {
    let player = cx.world.resource::<PlayerIndex>().get(uid);
    let in_scene = |&player: &Entity| {
        let presence = cx.world.get::<ScenePresence>(player);
        presence.is_some_and(|presence| presence.scene == cx.frame.scene)
    };

    player.filter(in_scene).ok_or(ScriptError::NoPlayer(uid))
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerIndex, PlayerUid, Recipient};
    use open_shen_proto::game::DeathZoneInfoNotify;

    use crate::testing::{Harness, OWNER};

    #[test]
    fn death_zone_status_reads_the_owners_map_by_id_or_by_the_groups_zone() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetDeathZoneStatus(context, 0))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330101))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330111))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 1))",
        );
        harness.put_death_zones();

        assert_eq!(harness.call(), ["1", "1", "0", "-1"]);
    }

    #[test]
    fn death_zone_status_is_minus_one_for_a_zone_the_owners_map_lacks() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetDeathZoneStatus(context, 0))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330111))",
        );
        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn change_death_zone_is_0_only_for_an_id_without_is_open() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ChangeDeathZone(context, 0, { is_open = false }))
             Record(context, ScriptLib.ChangeDeathZone(context, 0, {}))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, { is_open = true }))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, { is_open = 1 }))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, {}))
             Record(context, ScriptLib.ChangeDeathZone(context, 330111, nil))",
        );
        assert_eq!(harness.call(), ["-1", "0", "-1", "-1", "0", "0"]);
    }

    #[test]
    fn change_death_zone_switches_once_telling_the_world_and_the_zones_groups() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ChangeDeathZone(context, 0, { is_open = false }))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330101))
             Record(context, ScriptLib.ChangeDeathZone(context, 330101, { is_open = false }))
             Record(context, ScriptLib.ChangeDeathZone(context, 1, { is_open = true }))",
        );
        harness.put_death_zones();

        let recorded = harness.call();

        assert_eq!(recorded, ["0", "0", "0", "-1", "zone 330101 0 1"]);
        let [(to, notify)] = &harness.sent::<DeathZoneInfoNotify>()[..] else {
            panic!("one notify expected");
        };
        assert_eq!(*to, Recipient::World { except: None });
        let infos = notify.death_zone_info_list.iter();
        let zones: Vec<_> = infos.map(|info| (info.id, info.is_open)).collect();
        assert_eq!(zones, [(330101, false), (330111, false)]);
    }

    #[test]
    fn change_death_zone_is_minus_one_without_the_scene_owner() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.ChangeDeathZone(context, 330111, {}))
             Record(context, ScriptLib.GetDeathZoneStatus(context, 330111))",
        );
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn regional_play_vars_read_0_and_refuse_writes_without_a_held_play() {
        let mut harness = Harness::new(
            "Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2501))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 99, 2501))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 'x', 2501))
             Record(context, ScriptLib.SetRegionalPlayVarValue(context, 1, 2501, 10))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 100))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, -5))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 0))",
        );
        assert_eq!(
            harness.call(),
            ["0.0", "0.0", "0.0", "-1", "-1", "-1", "-1"]
        );
    }

    #[test]
    fn regional_play_vars_of_the_michiae_play_clamp_into_its_range() {
        let mut harness = Harness::new(
            "Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2501))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, -100))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2501))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 500))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2501))
             Record(context, ScriptLib.SetRegionalPlayVarValue(context, 1, 2500, -3))
             Record(context, ScriptLib.AddRegionalPlayVarValue(context, 1, 2501, 0))
             Record(context, ScriptLib.SetRegionalPlayVarValue(context, 1, 2600, 1))
             Record(context, ScriptLib.SetRegionalPlayVarValue(context, 99, 2500, 1))
             Record(context, '' .. ScriptLib.GetRegionalPlayVarValue(context, 1, 2502))",
        );
        harness.put_michiae();
        let expected = [
            "300.0", "0", "200.0", "0", "300.0", "0", "-1", "-1", "-1", "0.0",
        ];
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn set_dark_pressure_level_needs_the_michiae_play_and_an_erosion_area() {
        let call = "Record(context, ScriptLib.SetDarkPressureLevel(context, 1))
             Record(context, ScriptLib.SetDarkPressureLevel(context, 9))";
        let mut without = Harness::new(call);
        let mut with = Harness::new(call);
        with.put_michiae();

        assert_eq!(without.call(), ["-1", "-1"]);
        assert_eq!(with.call(), ["0", "-1"]);
    }
}
