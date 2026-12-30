use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{GadgetId, Uid};
use open_shen_world_gadget::vehicle::rider_vehicle_type;
use open_shen_world_gadget::{VehicleSpawn, create_player_vehicle};
use open_shen_world_scene::enter::ScenePresence;

use crate::gadget::vector;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "CreateVehicle", create_vehicle)?;
    bind(lua, lib, "GetPlayerVehicleType", get_player_vehicle_type)
}

pub(super) fn is_in_scene(cx: &ScriptCx, uid: Uid) -> bool {
    let player = cx.world.resource::<PlayerIndex>().get(uid);

    player
        .and_then(|player| cx.world.get::<ScenePresence>(player))
        .is_some_and(|presence| presence.scene == cx.frame.scene)
}

/// 0 on foot.
fn get_player_vehicle_type(cx: &mut ScriptCx, uid: u32) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    if !is_in_scene(cx, uid) {
        return Err(ScriptError::NoPlayer(uid));
    }

    let ridden = rider_vehicle_type(cx.world, uid);
    let code = ridden.and_then(|vehicle_type| vehicle_type.code());

    Ok(code.unwrap_or_default().into())
}

/// Creates a vehicle for a player in the frame's scene.
///
/// The gadget id, or 0.
fn create_vehicle(
    cx: &mut ScriptCx,
    (uid, vehicle_id, pos, rot): (u32, u32, Option<Table>, Option<Table>),
) -> Result<OrZero, ScriptError> {
    let uid = Uid(uid);
    if !is_in_scene(cx, uid) {
        return Err(ScriptError::NoPlayer(uid));
    }

    let spawn = VehicleSpawn {
        scene: cx.frame.scene,
        owner: uid,
        gadget_id: GadgetId(vehicle_id),
        pos: vector("pos", pos.as_ref())?,
        rot: vector("rot", rot.as_ref())?,
    };

    create_player_vehicle(cx.world, spawn).map_err(|error| ScriptError::BadArgument {
        name: "vehicle_id",
        message: error.to_string(),
    })?;

    Ok(OrZero(vehicle_id.into()))
}

#[cfg(test)]
mod tests {
    use open_shen_types::{UnixMillis, Vec3};
    use open_shen_world_gadget::Vehicle;
    use open_shen_world_gadget::vehicle::{DRIVER_SEAT, Rider};
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::testing::{BIG_WORLD, Harness, OWNER, PLAIN, SKIFF};

    fn group(body: &str) -> String {
        format!(
            "triggers = {{ {{ config_id = 100, name = \"call\", \
               event = EventType.EVENT_LUA_NOTIFY, source = \"\", action = \"action_call\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ triggers = {{ \"call\" }}, rand_weight = 100 }} }}\n\
             function action_call(context, evt)\n{body}\nend\n"
        )
    }

    #[test]
    fn create_vehicle_answers_the_gadget_id_for_a_player_in_the_scene_and_0_otherwise() {
        let own = group(&format!(
            "local at = {{ x = 150, y = 0, z = 150 }}\n\
             local rot = {{ x = 0, y = 90, z = 0 }}\n\
             Record(context, ScriptLib.CreateVehicle(context, {OWNER}, {SKIFF}, at, rot))\n\
             Record(context, ScriptLib.CreateVehicle(context, 99, {SKIFF}, at, rot))\n\
             Record(context, ScriptLib.CreateVehicle(context, {OWNER}, {PLAIN}, at, rot))\n\
             Record(context, ScriptLib.CreateVehicle(context, {OWNER}, {SKIFF}, nil, rot))"
        ));
        let mut harness = Harness::new(&[(7, own.as_str())]);
        let loaded = harness.load(7);
        let player = harness.player();
        let presence = ScenePresence {
            scene: harness.scene(),
            scene_id: BIG_WORLD,
            kind: SceneKind::BigWorld,
        };

        harness.world.entity_mut(player).insert(presence);

        harness.notify(loaded);

        assert_eq!(
            harness.log(),
            [SKIFF.0.to_string(), "0".into(), "0".into(), "0".into()]
        );
        let mut vehicles = harness.world.query::<&Vehicle>();
        let owners: Vec<Option<Uid>> = vehicles
            .iter(&harness.world)
            .map(|vehicle| vehicle.owner)
            .collect();
        assert_eq!(owners, [Some(OWNER)]);
    }

    #[test]
    fn the_vehicle_type_is_what_the_player_rides_0_on_foot_and_minus_1_off_the_scene() {
        let ask = group(&format!(
            "Record(context, ScriptLib.GetPlayerVehicleType(context, {OWNER}))"
        ));
        let mut harness = Harness::new(&[(7, ask.as_str())]);
        let loaded = harness.load(7);
        let player = harness.player();
        harness.notify(loaded);
        let presence = ScenePresence {
            scene: harness.scene(),
            scene_id: BIG_WORLD,
            kind: SceneKind::BigWorld,
        };
        harness.world.entity_mut(player).insert(presence);
        harness.notify(loaded);

        let spawn = VehicleSpawn {
            scene: harness.scene(),
            owner: OWNER,
            gadget_id: SKIFF,
            pos: Vec3::ZERO,
            rot: Vec3::ZERO,
        };
        let skiff = create_player_vehicle(&mut harness.world, spawn).unwrap();
        let rider = Rider {
            uid: OWNER,
            entered_at: UnixMillis(0),
            returns_to: None,
        };
        let mut held = harness.world.get_mut::<Vehicle>(skiff).unwrap();
        held.seats.insert(DRIVER_SEAT, rider);
        harness.notify(loaded);

        assert_eq!(harness.log(), ["-1", "0", "2"]);
    }
}
