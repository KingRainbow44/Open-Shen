//! Gadget controller callers: client request, ability action, gear timer, `ExecuteGadgetLua`.

use open_shen_ecs::prelude::*;
use open_shen_lua::CallArg;
use open_shen_lua::mlua::{self, FromLuaMulti, Lua, MultiValue, Table, Value};
use open_shen_proto::game::{ExecuteGadgetLuaReq, ExecuteGadgetLuaRsp, Retcode};
use open_shen_resources::{ActionParams, ConfigAction};
use open_shen_script::{
    GadgetCall, ScriptCx, ScriptError, bind_function, call_gadget, call_gadget_in_call,
    current_frame,
};
use open_shen_types::EntityId;
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_gadget::{Gadget, GearTicked};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::gadget::find_gadget;

const ON_CLIENT_EXECUTE_REQ: &str = "OnClientExecuteReq";
const ON_DIE: &str = "OnDie";
const ON_TIMER: &str = "OnTimer";

/// The call from 017's `GadgetController` row; `None` is official's "getScript failed".
pub(crate) fn gadget_call(world: &World, gadget: Entity) -> Option<GadgetCall> {
    let gadget_id = world.get::<Gadget>(gadget)?.gadget_id;
    let scene = world.get::<InScene>(gadget)?.scene;
    let data = &world.resource::<GameData>().0;
    let controller = data.gadget().controllers.get(gadget_id)?.controller()?;
    let group = world
        .get::<FromGroup>(gadget)
        .filter(|from| world.get_entity(from.group).is_ok())
        .map(|from| (from.group, from.group_id));

    Some(GadgetCall {
        gadget,
        scene,
        group,
        controller: controller.into(),
    })
}

/// Official `executeGadgetLua`: `SUCC` once the controller ran, `FAIL` without one or its function.
pub(crate) fn execute_gadget_lua(world: &mut World, gadget: Entity, params: [i64; 3]) -> Retcode {
    let Some(call) = gadget_call(world, gadget) else {
        debug!("{gadget} has no gadget controller to run {ON_CLIENT_EXECUTE_REQ}");
        return Retcode::FAIL;
    };
    match call_gadget(
        world,
        &call,
        ON_CLIENT_EXECUTE_REQ,
        &params.map(CallArg::Int),
    ) {
        Ok(true) => Retcode::SUCC,
        Ok(false) => {
            debug!(
                "gadget controller {} has no {ON_CLIENT_EXECUTE_REQ}",
                call.controller
            );
            Retcode::FAIL
        }
        Err(error) => {
            debug!("{ON_CLIENT_EXECUTE_REQ} on {gadget}: {error}");
            Retcode::FAIL
        }
    }
}

/// Official `onExecuteGadgetLuaReq`: any gadget of the player's scene, seen or not.
pub(crate) fn on_execute_gadget_lua_req(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExecuteGadgetLuaReq,
) -> ExecuteGadgetLuaRsp {
    let params = [req.param1, req.param2, req.param3].map(i64::from);
    let retcode = match requested_gadget(world, ctx.player, req.source_entity_id) {
        Ok(gadget) => execute_gadget_lua(world, gadget, params),
        Err(retcode) => retcode,
    };

    ExecuteGadgetLuaRsp {
        retcode: retcode.0,
        ..ExecuteGadgetLuaRsp::default()
    }
}

/// No current scene is official's -1, an id that is no gadget there `ENTITY_NOT_EXIST`.
fn requested_gadget(world: &World, player: Entity, entity_id: u32) -> Result<Entity, Retcode> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::FAIL)?
        .scene;
    entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|entity| world.get::<Gadget>(*entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)
}

/// Official `executeGadgetLuaHandler` runs the ability's own gadget, not the action's target.
pub(crate) fn execute_gadget_lua_action(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GadgetLua(params) = action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };
    if world.get::<Gadget>(ctx.entity).is_none() {
        debug!("ExecuteGadgetLua on {}, which is no gadget", ctx.entity);
        return Ok(());
    }

    let owner = ctx
        .modifier
        .and_then(|_| world.get::<InScene>(ctx.entity))
        .map_or(0, |in_scene| i64::from(in_scene.id));
    let params = [params.param1.into(), params.param2.into(), owner];
    execute_gadget_lua(world, ctx.entity, params);
    Ok(())
}

/// Official `Gadget::onDie`: `OnDie(context, element_type, strike_type)`, both 0 (no hurt kept).
pub(crate) fn on_gadget_die(world: &mut World, gadget: Entity) {
    let Some(call) = gadget_call(world, gadget) else {
        return;
    };
    // Official's die context never gets the gadget's group.
    let call = GadgetCall {
        group: None,
        ..call
    };
    if let Err(error) = call_gadget(world, &call, ON_DIE, &[CallArg::Int(0); 2]) {
        debug!("{ON_DIE} on {gadget}: {error}");
    }
}

/// Official `GearComp::onUpdateTimer`: `OnTimer(context, now)` when the controller has it.
pub(crate) fn on_gear_ticked(world: &mut World, ticked: &GearTicked) {
    let Some(call) = gadget_call(world, ticked.gadget) else {
        return;
    };
    // Official's timer context never gets the gadget's group.
    let call = GadgetCall {
        group: None,
        ..call
    };
    let now_s = i64::from(ticked.now_s);
    if let Err(error) = call_gadget(world, &call, ON_TIMER, &[CallArg::Int(now_s)]) {
        debug!("{ON_TIMER} on {}: {error}", ticked.gadget);
    }
}

/// `(group_id, config_id, param1, param2, param3)`; config id 0 is the context gadget.
type ExecuteArgs = (u32, u32, i32, i32, i32);

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    let function = lua.create_function(|lua, (context, args): (Value, MultiValue)| {
        let Value::Table(context) = context else {
            return Ok(-1);
        };
        let args = match ExecuteArgs::from_lua_multi(args, lua) {
            Ok(args) => args,
            Err(error) => {
                debug!("ScriptLib.ExecuteGadgetLua: {error}");
                return Ok(-1);
            }
        };
        Ok(execute_in_call(lua, &context, args))
    })?;
    bind_function(lib, "ExecuteGadgetLua", function)
}

/// Official `ScriptLib::ExecuteGadgetLua`: 0 once the controller ran, else -1.
fn execute_in_call(lua: &Lua, context: &Table, args: ExecuteArgs) -> i64 {
    let (group_id, config_id, param1, param2, param3) = args;
    let resolve = |world: &mut World| -> Result<GadgetCall, ScriptError> {
        let frame = current_frame(world).ok_or(ScriptError::NoContextGadget)?;
        let mut cx = ScriptCx { world, frame };
        let gadget = match config_id {
            0 => cx.context_gadget()?,
            _ => find_gadget(&mut cx, group_id, config_id)?,
        };
        let gadget_id = cx.world.get::<Gadget>(gadget).map(|held| held.gadget_id);
        gadget_call(cx.world, gadget)
            .ok_or_else(|| ScriptError::NoController(format!("of {gadget_id:?}").into()))
    };
    let params = [param1, param2, param3].map(|param| CallArg::Int(param.into()));
    match call_gadget_in_call(lua, context, resolve, ON_CLIENT_EXECUTE_REQ, &params) {
        Ok(true) => 0,
        Ok(false) => {
            debug!("ScriptLib.ExecuteGadgetLua: no {ON_CLIENT_EXECUTE_REQ}");
            -1
        }
        Err(error) => {
            debug!("ScriptLib.ExecuteGadgetLua: {error}");
            -1
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use open_shen_lua::ScriptEvent;
    use open_shen_proto::game::ExecuteGadgetLuaReq;
    use open_shen_resources::{ActionKind, ActionParams, ConfigTypeName, GadgetLuaParams};
    use open_shen_script::CallStack;
    use open_shen_types::{ClientSeq, SceneId, Uid};
    use open_shen_world_ability::{InstancedAbilityId, InstancedModifierId, ModifierScope};
    use open_shen_world_combat::{HpReason, kill};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::testing::controller_harness;

    #[test]
    fn execute_gadget_lua_runs_on_client_execute_req_in_the_gadget_group() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        let retcode = execute_gadget_lua(&mut harness.world, plain, [7, 8, 9]);
        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(harness.log(), ["exec 7 8 9 7"]);
        assert!(harness.world.resource::<CallStack>().top().is_none());
    }

    #[test]
    fn execute_gadget_lua_without_a_controller_or_its_function_fails() {
        let (mut harness, group) = controller_harness("");
        for config in [3, 4] {
            let gadget = harness.gadget(group, config).unwrap();
            let retcode = execute_gadget_lua(&mut harness.world, gadget, [7, 8, 9]);
            assert_eq!(retcode, Retcode::FAIL);
        }
        assert_eq!(
            execute_gadget_lua(&mut harness.world, group, [7, 8, 9]),
            Retcode::FAIL
        );
        assert!(harness.log().is_empty());
    }

    #[test]
    fn the_client_request_answers_the_call_or_a_missing_entity() {
        let (mut harness, group) = controller_harness("");
        let player = harness.player();
        let presence = ScenePresence {
            scene: harness.scene(),
            scene_id: SceneId(3),
            kind: SceneKind::BigWorld,
        };
        harness.world.entity_mut(player).insert(presence);
        let ctx = HandlerCtx {
            uid: Uid(1),
            player,
            client_seq: ClientSeq::NONE,
            sent_ms: None,
        };
        let plain = harness.gadget(group, 1).unwrap();
        let req = |entity_id| ExecuteGadgetLuaReq {
            source_entity_id: entity_id,
            param1: 7,
            param2: 8,
            param3: 9,
            ..ExecuteGadgetLuaReq::default()
        };

        let plain_id = harness.entity_id(plain).raw();
        let rsp = on_execute_gadget_lua_req(&mut harness.world, &ctx, req(plain_id));
        assert_eq!(rsp.retcode, Retcode::SUCC.0);
        assert_eq!(harness.log(), ["exec 7 8 9 7"]);

        let rsp = on_execute_gadget_lua_req(&mut harness.world, &ctx, req(plain_id + 999));
        assert_eq!(rsp.retcode, Retcode::ENTITY_NOT_EXIST.0);
    }

    #[test]
    fn the_ability_action_runs_the_entity_controller_with_the_modifier_owner_as_param3() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        let gear = harness.gadget(group, 2).unwrap();
        let worktop = harness.gadget(group, 3).unwrap();
        let action = ConfigAction {
            kind: ActionKind::ExecuteGadgetLua,
            type_name: ConfigTypeName("ExecuteGadgetLua".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetLua(GadgetLuaParams {
                param1: 5,
                param2: 6,
            }),
        };
        let payload = Default::default();
        let ctx = |entity, target, modifier| ExecCtx {
            entity,
            caster: entity,
            target,
            ability: InstancedAbilityId(1),
            modifier,
            payload: &payload,
            sender: None,
        };
        let modifier = Some((ModifierScope::Ability, InstancedModifierId(1)));

        let calls = [
            ctx(plain, plain, None),
            ctx(gear, worktop, modifier),
            ctx(worktop, plain, None),
            ctx(group, plain, None),
        ];
        for ctx in &calls {
            execute_gadget_lua_action(&mut harness.world, ctx, &action).unwrap();
        }
        let gear_id = harness.entity_id(gear).raw();
        assert_eq!(
            harness.log(),
            ["exec 5 6 0 7".to_owned(), format!("exec 5 6 {gear_id} 7")]
        );
    }

    #[test]
    fn a_dead_gadget_runs_its_controller_on_die_without_a_group() {
        let (mut harness, group) = controller_harness("");
        for config in [1, 3, 4] {
            let gadget = harness.gadget(group, config).unwrap();
            harness.give_hp(gadget, 100.0);
            kill(&mut harness.world, gadget, HpReason::SubAbility, None);
        }

        harness.settle();

        assert_eq!(harness.log(), ["die 0 0 1 0"]);
        assert_eq!(harness.gadget(group, 1), None);
    }

    #[test]
    fn a_gear_runs_its_controller_on_timer_each_second_without_a_group() {
        let (mut harness, _) = controller_harness("");
        let now_s = harness.world.resource::<WallClock>().now().0 / 1000;
        harness.advance(Duration::from_secs(2));
        let expected = [1, 2].map(|after| format!("timer 0 {} 2", now_s + after));
        assert_eq!(harness.log(), expected);
    }

    #[test]
    fn every_controller_call_starts_from_a_fresh_chunk() {
        let (mut harness, group) = controller_harness(
            "ScriptLib.ExecuteGadgetLua(context, 0, 1, 6, 0, 0)\n\
             ScriptLib.ExecuteGadgetLua(context, 0, 2, 6, 0, 0)",
        );
        let plain = harness.gadget(group, 1).unwrap();
        for _ in 0..2 {
            execute_gadget_lua(&mut harness.world, plain, [6, 0, 0]);
        }
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(harness.log(), ["1", "1", "1", "1"]);
    }

    #[test]
    fn execute_gadget_lua_from_a_trigger_runs_the_found_gadget_and_returns_its_status() {
        let (mut harness, group) = controller_harness(
            "Record(context, ScriptLib.ExecuteGadgetLua(context, 0, 1, 7, 8, 9))\n\
             Record(context, ScriptLib.ExecuteGadgetLua(context, 7, 99, 1, 2, 3))\n\
             Record(context, ScriptLib.ExecuteGadgetLua(context, 0, 3, 1, 2, 3))\n\
             Record(context, ScriptLib.ExecuteGadgetLua(context, 0, 0, 1, 2, 3))",
        );
        harness.raise(group, EventType::LuaNotify, ScriptEvent::default());
        assert_eq!(harness.log(), ["exec 7 8 9 7", "0", "-1", "-1", "-1"]);
        assert!(harness.world.resource::<CallStack>().top().is_none());
    }
}
