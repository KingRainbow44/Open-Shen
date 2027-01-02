//! Controller callers: client request, ability action, gear timer, deaths, `ExecuteGadgetLua`.

pub(super) mod context;

use open_shen_ecs::prelude::*;
use open_shen_lua::CallArg;
use open_shen_lua::mlua::{self, FromLuaMulti, Lua, MultiValue, Table, Value};
use open_shen_proto::game::{ExecuteGadgetLuaReq, ExecuteGadgetLuaRsp, Retcode};
use open_shen_resources::{ActionParams, ActionTarget, ConfigAction};
use open_shen_script::{
    GadgetCall, MonsterCall, ScriptCx, ScriptError, bind_function, call_gadget,
    call_gadget_in_call, call_monster, current_frame,
};
use open_shen_types::{ElementType, EntityId, Uid};
use open_shen_world_ability::{ExecCtx, ExecError};
use open_shen_world_combat::CreatureHurt;
use open_shen_world_gadget::{Gadget, GearTicked, Monster, MonsterWeapon};
use open_shen_world_group::group::FromGroup;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::{InScene, entity_by_id};
use tracing::debug;

use crate::gadget::find_gadget;

const ON_BE_HURT: &str = "OnBeHurt";
const ON_CLIENT_EXECUTE_REQ: &str = "OnClientExecuteReq";
const ON_DIE: &str = "OnDie";
const ON_TIMER: &str = "OnTimer";
/// The strike type of a death when no hit's hurt context is held.
const NO_HURT_STRIKE_TYPE: i64 = 5;

/// The call from the gadget's controller row.
///
/// `None` when it has no script.
pub(crate) fn gadget_call(world: &World, gadget: Entity) -> Option<GadgetCall> {
    let gadget_id = match world.get::<Gadget>(gadget) {
        Some(gadget) => gadget.gadget_id,
        None => world.get::<MonsterWeapon>(gadget)?.gadget_id,
    };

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
        uid: None,
        controller: controller.into(),
    })
}

/// Runs the gadget's controller for `uid`, whose client asked.
///
/// Answers `SUCC` once it ran, `FAIL` without one or its function.
pub(crate) fn execute_gadget_lua(
    world: &mut World,
    gadget: Entity,
    uid: Option<Uid>,
    params: [i64; 3],
) -> Retcode {
    let Some(call) = gadget_call(world, gadget) else {
        debug!("{gadget} has no gadget controller to run {ON_CLIENT_EXECUTE_REQ}");
        return Retcode::FAIL;
    };

    let call = GadgetCall { uid, ..call };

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

/// Runs the controller of any gadget in the player's scene, seen or not.
pub(crate) fn on_execute_gadget_lua_req(
    world: &mut World,
    ctx: &HandlerCtx,
    req: ExecuteGadgetLuaReq,
) -> ExecuteGadgetLuaRsp {
    let params = [req.param1, req.param2, req.param3].map(i64::from);
    let retcode = match requested_gadget(world, ctx.player, req.source_entity_id) {
        Ok(gadget) => execute_gadget_lua(world, gadget, Some(ctx.uid), params),
        Err(retcode) => retcode,
    };

    ExecuteGadgetLuaRsp {
        retcode: retcode.0,
        ..ExecuteGadgetLuaRsp::default()
    }
}

/// Finds the requested gadget.
///
/// No current scene is -1, an id that is no gadget there `ENTITY_NOT_EXIST`.
fn requested_gadget(world: &World, player: Entity, entity_id: u32) -> Result<Entity, Retcode> {
    let scene = world
        .get::<ScenePresence>(player)
        .ok_or(Retcode::FAIL)?
        .scene;
    entity_by_id(world, scene, EntityId::from_raw(entity_id))
        .filter(|entity| world.get::<Gadget>(*entity).is_some())
        .ok_or(Retcode::ENTITY_NOT_EXIST)
}

/// Runs the controller of the action's target, as the client resolved it.
pub(crate) fn execute_gadget_lua_action(
    world: &mut World,
    ctx: &ExecCtx,
    action: &ConfigAction,
) -> Result<(), ExecError> {
    let ActionParams::GadgetLua(params) = action.params else {
        return Err(ExecError::Invalid(action.type_name.clone()));
    };

    let gadget = match action.target {
        ActionTarget::SelfEntity => ctx.entity,
        _ => ctx.target,
    };

    if world.get::<Gadget>(gadget).is_none() {
        debug!("ExecuteGadgetLua on {gadget}, which is no gadget");
        return Ok(());
    }

    let owner = ctx
        .modifier
        .and_then(|_| world.get::<InScene>(ctx.entity))
        .map_or(0, |in_scene| i64::from(in_scene.id));
    let params = [params.param1.into(), params.param2.into(), owner];
    execute_gadget_lua(world, gadget, ctx.sender, params);

    Ok(())
}

/// Calls `OnDie(context, element_type, strike_type)`, both 0 (no hurt kept).
pub(crate) fn on_gadget_die(world: &mut World, gadget: Entity) {
    let Some(call) = gadget_call(world, gadget) else {
        return;
    };

    // The die context carries no group.
    let call = GadgetCall { group: None, ..call };
    if let Err(error) = call_gadget(world, &call, ON_DIE, &[CallArg::Int(0), CallArg::Int(0)]) {
        debug!("{ON_DIE} on {gadget}: {error}");
    }
}

/// Calls `OnDie(context, element_type, strike_type)` once dropped, if defined.
pub(crate) fn on_monster_die(world: &mut World, monster: Entity, hit_element: Option<ElementType>) {
    let Some(call) = monster_call(world, monster) else {
        return;
    };

    // A hit's strike type is a server attack property never recovered, as for `OnBeHurt`.
    let (element, strike) = match hit_element {
        Some(element) => (i64::from(element.code()), 0),
        None => (0, NO_HURT_STRIKE_TYPE),
    };

    let args = [CallArg::Int(element), CallArg::Int(strike)];
    if let Err(error) = call_monster(world, &call, ON_DIE, &args) {
        debug!("{ON_DIE} on {monster}: {error}");
    }
}

/// The 7.2 excel's `serverScript`.
fn monster_call(world: &World, monster: Entity) -> Option<MonsterCall> {
    let monster_id = world.get::<Monster>(monster)?.monster_id;
    let scene = world.get::<InScene>(monster)?.scene;
    let data = &world.resource::<GameData>().0;
    let controller = data.monster().monsters.get(monster_id)?.controller()?;

    Some(MonsterCall { monster, scene, controller: controller.into() })
}

/// Calls `OnBeHurt(context, element_type, strike_type, is_host)` with strike 0.
pub(crate) fn on_creature_hurt(world: &mut World, hurt: &CreatureHurt) {
    let Some(call) = gadget_call(world, hurt.target) else {
        return;
    };

    let call = GadgetCall { uid: hurt.attacker_uid, ..call };
    let is_host = hurt.attacker_uid == Some(world.resource::<WorldOwner>().uid);
    let args = [
        CallArg::Int(hurt.element.code().into()),
        CallArg::Int(0),
        CallArg::Bool(is_host),
    ];
    if let Err(error) = call_gadget(world, &call, ON_BE_HURT, &args) {
        debug!("{ON_BE_HURT} on {}: {error}", hurt.target);
    }
}

/// Calls `OnTimer(context, now)` when the controller has it.
pub(crate) fn on_gear_ticked(world: &mut World, ticked: &GearTicked) {
    let Some(call) = gadget_call(world, ticked.gadget) else {
        return;
    };

    // The timer context carries no group.
    let call = GadgetCall { group: None, ..call };
    let now_s = i64::from(ticked.now_s);
    if let Err(error) = call_gadget(world, &call, ON_TIMER, &[CallArg::Int(now_s)]) {
        debug!("{ON_TIMER} on {}: {error}", ticked.gadget);
    }
}

/// Takes `(group_id, config_id, param1, param2, param3)`.
///
/// Config id 0 is the context gadget.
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

/// Answers 0 once the controller ran, else -1.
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
    use open_shen_resources::{
        ActionKind, ActionParams, ConfigTypeName, GadgetLuaParams, KillSelfType, PackDir,
        ResourcesConfig,
    };
    use open_shen_script::CallStack;
    use open_shen_types::{ClientSeq, ElementType, SceneId, Uid};
    use open_shen_world_ability::{InstancedAbilityId, InstancedModifierId, ModifierScope};
    use open_shen_world_combat::{CreatureDied, CreatureHurt, HpReason, kill};
    use open_shen_world_gadget::{GadgetState, GadgetStateComp, kill_monster};
    use open_shen_world_group::consts::EventType;
    use open_shen_world_scene::enter::ScenePresence;
    use open_shen_world_scene::kind::SceneKind;

    use super::*;
    use crate::testing::{ARMED, HILI, Harness, MOLE, OWNER, PLAIN, PROBE, controller_harness};

    /// Group 7: `MOLE` 1 and 2, `HILI` 3, and a `MONSTER_DIE_BEFORE_LEAVE_SCENE` probe.
    fn mole_camp() -> (Harness, Entity) {
        let group = format!(
            "monsters = {{\n\
               {{ config_id = 1, monster_id = {MOLE}, pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 2, monster_id = {MOLE}, pos = {{ x = 151, y = 0, z = 150 }}, level = 1 }},\n\
               {{ config_id = 3, monster_id = {HILI}, pos = {{ x = 152, y = 0, z = 150 }}, level = 1 }},\n\
             }}\n\
             triggers = {{ {{ config_id = 100, name = \"before\", \
               event = EventType.EVENT_MONSTER_DIE_BEFORE_LEAVE_SCENE, source = \"\", \
               action = \"action_before\", trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1, 2, 3 }}, triggers = {{ \"before\" }}, \
               rand_weight = 100 }} }}\n\
             function action_before(context, evt) Record(context, 'before ' .. evt.param1) end\n"
        );
        let mut harness = Harness::new(&[(7, group.as_str())]);
        let loaded = harness.load(7);

        (harness, loaded)
    }

    #[test]
    fn a_monster_controllers_on_die_runs_in_the_scene_and_one_without_runs_nothing() {
        let (mut harness, group) = mole_camp();
        let (mole, hili) = (
            harness.monster(group, 1).unwrap(),
            harness.monster(group, 3).unwrap(),
        );

        kill_monster(&mut harness.world, mole, None);
        harness.settle();
        kill_monster(&mut harness.world, hili, None);
        harness.settle();

        assert_eq!(harness.log(), ["die 0 5 0 0", "before 1", "before 3"]);
        assert!(harness.world.resource::<CallStack>().top().is_none());
    }

    #[test]
    fn on_die_takes_the_killing_hits_element_or_the_no_hurt_defaults() {
        let (mut harness, group) = mole_camp();
        let (hit, scripted) = (
            harness.monster(group, 1).unwrap(),
            harness.monster(group, 2).unwrap(),
        );
        let died = CreatureDied {
            entity: hit,
            scene: harness.scene(),
            killer: Some(OWNER),
            killer_entity: None,
            reason: HpReason::SubAvatar,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: Some(ElementType::Ice),
            ability: None,
        };

        emit(&mut harness.world, died);
        harness.settle();
        kill_monster(&mut harness.world, scripted, None);
        harness.settle();

        let log = harness.log();
        assert_eq!(log, ["die 5 0 0 0", "before 1", "die 0 5 0 0", "before 2"]);
    }

    #[test]
    fn execute_gadget_lua_runs_on_client_execute_req_in_the_gadget_group() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        let retcode = execute_gadget_lua(&mut harness.world, plain, None, [7, 8, 9]);
        assert_eq!(retcode, Retcode::SUCC);
        assert_eq!(harness.log(), ["exec 7 8 9 7"]);
        assert!(harness.world.resource::<CallStack>().top().is_none());
    }

    #[test]
    fn the_controller_sees_the_uid_whose_client_asked() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        execute_gadget_lua(&mut harness.world, plain, Some(OWNER), [7, 7, 0]);
        assert_eq!(harness.log(), [format!("by {OWNER}")]);
    }

    #[test]
    fn execute_gadget_lua_without_a_controller_or_its_function_fails() {
        let (mut harness, group) = controller_harness("");
        for config in [3, 4] {
            let gadget = harness.gadget(group, config).unwrap();
            let retcode = execute_gadget_lua(&mut harness.world, gadget, None, [7, 8, 9]);
            assert_eq!(retcode, Retcode::FAIL);
        }

        assert_eq!(
            execute_gadget_lua(&mut harness.world, group, None, [7, 8, 9]),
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
            params: ActionParams::GadgetLua(GadgetLuaParams { param1: 5, param2: 6 }),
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
    fn the_ability_action_runs_the_controller_of_the_target_it_names() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 3).unwrap();
        let payload = Default::default();
        let ctx = ExecCtx {
            entity: worktop,
            caster: worktop,
            target: plain,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };

        for target in [ActionTarget::Applier, ActionTarget::SelfEntity] {
            let action = ConfigAction {
                kind: ActionKind::ExecuteGadgetLua,
                type_name: ConfigTypeName("ExecuteGadgetLua".into()),
                target,
                predicates: Vec::new(),
                params: ActionParams::GadgetLua(GadgetLuaParams { param1: 5, param2: 6 }),
            };
            execute_gadget_lua_action(&mut harness.world, &ctx, &action).unwrap();
        }

        assert_eq!(harness.log(), ["exec 5 6 0 7"]);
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
    fn a_dead_monster_weapon_runs_its_gadget_controllers_on_die() {
        let group = format!(
            "monsters = {{ {{ config_id = 1, monster_id = {ARMED}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ monsters = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let controllers = [(PLAIN, "probe", PROBE)];
        let mut harness = Harness::with_controllers(&[(7, group.as_str())], &controllers);
        let loaded = harness.load(7);
        let monster = harness.monster(loaded, 1).unwrap();
        let weapon = harness.world.get::<Monster>(monster).unwrap().weapons[0];
        let died = CreatureDied {
            entity: weapon,
            scene: harness.scene(),
            killer: Some(OWNER),
            killer_entity: None,
            reason: HpReason::SubAvatar,
            attack_tag: None,
            kill_self_type: KillSelfType::None,
            ban_drop: false,
            hit_element: None,
            ability: None,
        };

        emit(&mut harness.world, died);
        harness.settle();

        assert_eq!(harness.log(), ["die 0 0 0 0"]);
        assert!(harness.world.get_entity(weapon).is_err());
    }

    #[test]
    fn a_hurt_gadget_runs_on_be_hurt_with_its_element_host_flag_and_attacker_uid() {
        let (mut harness, group) = controller_harness("");
        let plain = harness.gadget(group, 1).unwrap();
        let worktop = harness.gadget(group, 3).unwrap();
        let flower = harness.gadget(group, 4).unwrap();
        let hits = [
            (plain, Some(OWNER)),
            (plain, Some(Uid(2))),
            (plain, None),
            (worktop, Some(OWNER)),
            (flower, Some(OWNER)),
        ];
        for (target, attacker_uid) in hits {
            let hurt = CreatureHurt { target, attacker_uid, element: ElementType::Fire };
            emit(&mut harness.world, hurt);
        }

        harness.settle();

        let fire = ElementType::Fire.code();
        let expected = [("true", 1), ("false", 2), ("false", 0)]
            .map(|(host, uid)| format!("hurt {fire} 0 {host} 7 {uid}"));
        assert_eq!(harness.log(), expected);
    }

    #[test]
    fn the_pack_fire_controller_lights_its_monument_on_pyro_only() {
        let Some(pack) = std::env::var_os("OPEN_SHEN_TEST_PACK") else {
            eprintln!("skipped: OPEN_SHEN_TEST_PACK is unset");
            return;
        };

        let pack = PackDir::open(&ResourcesConfig { path: pack.into() }).unwrap();
        let scripts = pack.read_scripts().unwrap();
        let fire = scripts
            .iter()
            .find(|(path, _)| path == "Gadget/FireController.lua");
        let source = String::from_utf8_lossy(&fire.unwrap().1).into_owned();
        let group = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, pos = {{ x = 150, y = 0, z = 150 }}, \
               level = 1 }} }}\n\
             triggers = {{ {{ config_id = 100, name = \"lit\", \
               event = EventType.EVENT_GADGET_STATE_CHANGE, source = \"\", action = \"action_lit\", \
               trigger_count = 0 }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, triggers = {{ \"lit\" }}, rand_weight = 100 }} }}\n\
             function action_lit(context, evt)\n\
               Record(context, evt.param1 .. ' ' .. evt.param2 .. ' ' .. evt.param3)\n\
             end\n"
        );
        let controllers = [(PLAIN, "FireController", source.as_str())];
        let mut harness = Harness::with_controllers(&[(7, group.as_str())], &controllers);
        let group = harness.load(7);
        let torch = harness.gadget(group, 1).unwrap();
        let hurt = |harness: &mut Harness, element| {
            let hurt = CreatureHurt { target: torch, attacker_uid: Some(OWNER), element };
            emit(&mut harness.world, hurt);
            harness.settle();

            harness.log()
        };

        assert!(hurt(&mut harness, ElementType::Water).is_empty());
        assert_eq!(hurt(&mut harness, ElementType::Fire), ["201 1 0"]);
        assert!(hurt(&mut harness, ElementType::Fire).is_empty());
    }

    /// The body of the pack's `Chest_Interact`, the controller of bramble chest 70211103.
    const CHEST_INTERACT: &str = "function OnClientExecuteReq(context, param1, param2, param3)\n\
           if param1 == 0 then ScriptLib.SetGadgetState(context, GadgetState.Default) end\n\
         end\n";

    #[test]
    fn burning_the_brambles_off_runs_chest_interact_and_opens_the_chest() {
        let group = format!(
            "gadgets = {{ {{ config_id = 1, gadget_id = {PLAIN}, \
               pos = {{ x = 150, y = 0, z = 150 }}, level = 1, state = GadgetState.ChestBramble }} }}\n\
             init_config = {{ suite = 1 }}\n\
             suites = {{ {{ gadgets = {{ 1 }}, rand_weight = 100 }} }}\n"
        );
        let controllers = [(PLAIN, "Chest_Interact", CHEST_INTERACT)];
        let mut harness = Harness::with_controllers(&[(7, group.as_str())], &controllers);
        let group = harness.load(7);
        let chest = harness.gadget(group, 1).unwrap();
        let burnt = ConfigAction {
            kind: ActionKind::ExecuteGadgetLua,
            type_name: ConfigTypeName("ExecuteGadgetLua".into()),
            target: open_shen_resources::ActionTarget::SelfEntity,
            predicates: Vec::new(),
            params: ActionParams::GadgetLua(GadgetLuaParams::default()),
        };

        let payload = Default::default();
        let ctx = ExecCtx {
            entity: chest,
            caster: chest,
            target: chest,
            ability: InstancedAbilityId(1),
            modifier: None,
            payload: &payload,
            sender: None,
        };

        let state = |harness: &Harness| harness.world.get::<GadgetStateComp>(chest).unwrap().0;
        let wrapped = state(&harness);

        execute_gadget_lua_action(&mut harness.world, &ctx, &burnt).unwrap();

        assert_eq!(wrapped, GadgetState::CHEST_BRAMBLE);
        assert_eq!(state(&harness), GadgetState::DEFAULT);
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
            execute_gadget_lua(&mut harness.world, plain, None, [6, 0, 0]);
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
