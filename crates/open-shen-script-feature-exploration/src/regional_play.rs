use open_shen_ecs::prelude::*;
use open_shen_feature_exploration::death_zone::{self, Switch};
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use open_shen_world_group::find_active_group;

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

/// Official skips a nil or non-table param, or no `is_open`, with 0; a non-boolean one throws.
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

/// Id 0 is the frame's group's zone, official `findDeathZoneIdByGroupId`; both need the owner.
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
    let data = cx.world.resource::<GameData>().0.clone();

    death_zone::zone_of_group(data.exploration(), group_id).ok_or_else(|| {
        ScriptError::BadArgument {
            name: "death_zone_id",
            message: format!("0, and group {group_id} is in no death zone's group list"),
        }
    })
}

fn unheld(zone_id: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "death_zone_id",
        message: format!("{zone_id} is in no death zone config or not in the owner's map"),
    }
}

/// Official `EVENT_DEATH_ZONE_STATUS_CHANGE` to each active group the zone lists, from the owner.
fn raise_status_change(cx: &mut ScriptCx, zone_id: u32, is_open: bool) {
    let data = cx.world.resource::<GameData>().0.clone();
    let Some(zone) = data.exploration().death_zones.get(zone_id) else {
        return;
    };

    for &group_id in &zone.group_list {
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

/// No play ever sets a var, so an online uid reads 0.0 like an offline one.
fn var_value(_cx: &mut ScriptCx, _args: (u32, u32)) -> Result<f32, ScriptError> {
    Ok(0.0)
}

fn set_var(
    _cx: &mut ScriptCx,
    (_uid, var_type, _value): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    Err(no_play(var_type))
}

/// Official adds or subtracts through the same set, which fails, and refuses 0 before it.
fn add_var(
    _cx: &mut ScriptCx,
    (_uid, var_type, _value): (u32, u32, f32),
) -> Result<i64, ScriptError> {
    Err(no_play(var_type))
}

fn no_play(var_type: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "var_type",
        message: format!("no regional play owns {var_type}: the play config is server-only"),
    }
}

/// Official needs the player's last regional play to be Michiae Matsuri's, and none is created.
fn set_dark_pressure_level(_cx: &mut ScriptCx, _level: u32) -> Result<i64, ScriptError> {
    Err(ScriptError::BadArgument {
        name: "context",
        message: "the player has no regional play: the play config is server-only".into(),
    })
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
    fn regional_play_vars_read_a_float_0_and_refuse_every_write() {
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
    fn set_dark_pressure_level_is_minus_one() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.SetDarkPressureLevel(context, 2))");

        assert_eq!(harness.call(), ["-1"]);
    }
}
