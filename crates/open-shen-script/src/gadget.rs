//! Controller calls: gadgets' (official `Gadget::executeGadgetLua`), monsters' `OnDie`.

use std::collections::BTreeMap;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Mutex, PoisonError};

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, AnyUserData, Lua, Table, Value, Variadic};
use open_shen_lua::{
    CallArg, ChunkKey, ContextFields, HOST_KEY, ScriptEvent, Vm, context_table, run_chunk_in_call,
};
use open_shen_types::{EntityId, GroupId, Uid};
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::vm::lua_running;
use open_shen_world_group::{GroupError, run_lua_call};
use tracing::warn;

use crate::bind::bind;
use crate::cx::ScriptCx;
use crate::error::ScriptError;
use crate::frame::{CallFrame, CallStack, FrameSource};

/// The gadget a controller call runs on, resolved by the crate that owns gadgets.
#[derive(Clone, Debug)]
pub struct GadgetCall {
    pub gadget: Entity,
    pub scene: Entity,
    /// The context's group; `None` for the gear timer, which official leaves unset.
    pub group: Option<(Entity, GroupId)>,
    /// The context's uid; only `OnBeHurt` sets it, to the attacker's owning player.
    pub uid: Option<Uid>,
    /// Official `GadgetExcelConfig::server_script`, run from `Gadget/<controller>.lua`.
    pub controller: Arc<str>,
}

/// The monster a controller call runs on; official `Monster::getScript`.
#[derive(Clone, Debug)]
pub struct MonsterCall {
    pub monster: Entity,
    pub scene: Entity,
    /// Official `MonsterExcelConfig::server_script`, run from `Monster/<controller>.lua`.
    pub controller: Arc<str>,
}

/// Official `Monster::onDie`'s call: a context of the scene and owner uid; false without it.
pub fn call_monster(
    world: &mut World,
    call: &MonsterCall,
    function: &str,
    args: &[CallArg],
) -> Result<bool, ScriptError> {
    let frame = CallFrame {
        scene: call.scene,
        group_id: GroupId(0),
        group: None,
        source: FrameSource::Monster(call.monster),
        uid: None,
        owner_uid: world.resource::<WorldOwner>().uid,
        source_entity: None,
        target_entity: None,
        chunk: ChunkKey::Monster(call.controller.to_string()),
        function: function.into(),
        trigger: None,
    };
    let path = format!("Monster/{}.lua", call.controller);
    let returned = run_script(world, &call.controller, &path, frame, args)?;

    Ok(returned.is_some())
}

/// Runs `function(context, args...)` on a fresh controller run outside any call; false without it.
pub fn call_gadget(
    world: &mut World,
    call: &GadgetCall,
    function: &str,
    args: &[CallArg],
) -> Result<bool, ScriptError> {
    let frame = gadget_frame(world, call, function, CallIds::default());
    let returned = run_controller(world, call, frame, args)?;

    Ok(returned.is_some())
}

/// The ability call's source and target entities, which only its context carries.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CallIds {
    pub source: Option<EntityId>,
    pub target: Option<EntityId>,
}

/// `call_gadget` with `frame` pushed, giving the function's return; a Lua error returns 0.
pub(crate) fn run_controller(
    world: &mut World,
    call: &GadgetCall,
    frame: CallFrame,
    args: &[CallArg],
) -> Result<Option<i64>, ScriptError> {
    let path = controller_path(&call.controller);
    run_script(world, &call.controller, &path, frame, args)
}

/// Runs `frame`'s chunk fresh from `path`, then its function; a Lua error returns 0.
fn run_script(
    world: &mut World,
    controller: &Arc<str>,
    path: &str,
    frame: CallFrame,
    args: &[CallArg],
) -> Result<Option<i64>, ScriptError> {
    with_frame(world, frame, |vm, world, key, function, fields| {
        if vm.reload_chunk(key.clone(), path).is_err() {
            return Err(ScriptError::NoController(controller.clone()));
        }
        if !vm.has_function(key, function) {
            return Ok(None);
        }
        match vm.call_with_args(key, function, world, fields, args) {
            Ok(returned) => Ok(Some(returned)),
            Err(error) => {
                log_controller_failure(controller, function, &error.to_string());
                Ok(Some(0))
            }
        }
    })
}

/// Runs `body` on the VM outside any call with `frame` pushed, popped again on every path.
pub(crate) fn with_frame<T>(
    world: &mut World,
    frame: CallFrame,
    body: impl FnOnce(&mut Vm, &mut World, &ChunkKey, &str, &ContextFields) -> Result<T, ScriptError>,
) -> Result<T, ScriptError> {
    if lua_running(world) {
        return Err(GroupError::LuaRunning.into());
    }
    let fields = context_fields(&frame);
    let key = frame.chunk.clone();
    let function = frame.function.clone();
    world.resource_mut::<CallStack>().push(frame);

    let called = panic::catch_unwind(AssertUnwindSafe(|| {
        run_lua_call(world, |vm, world| body(vm, world, &key, &function, &fields))
    }));
    world.resource_mut::<CallStack>().pop();
    let called = called.unwrap_or_else(|payload| panic::resume_unwind(payload));

    called?
}

/// `call_gadget` from inside a running call, through the caller's host and budget.
pub fn call_gadget_in_call(
    lua: &Lua,
    context: &Table,
    resolve: impl FnOnce(&mut World) -> Result<GadgetCall, ScriptError>,
    function: &str,
    args: &[CallArg],
) -> Result<bool, ScriptError> {
    let nested = |error: mlua::Error| ScriptError::Nested(error.to_string());
    let host: AnyUserData = context.raw_get(HOST_KEY).map_err(nested)?;
    let entered = host
        .borrow_mut_scoped(|world: &mut World| enter(world, resolve, function))
        .map_err(nested)??;
    let (call, fields) = entered;

    let called = panic::catch_unwind(AssertUnwindSafe(|| {
        run_in_call(lua, &host, &call, &fields, function, args)
    }));
    host.borrow_mut_scoped(|world: &mut World| world.resource_mut::<CallStack>().pop())
        .map_err(nested)?;

    called.unwrap_or_else(|payload| panic::resume_unwind(payload))
}

/// Pushes the controller frame inside the caller's host.
fn enter(
    world: &mut World,
    resolve: impl FnOnce(&mut World) -> Result<GadgetCall, ScriptError>,
    function: &str,
) -> Result<(GadgetCall, ContextFields), ScriptError> {
    if world.get_resource_or_init::<CallStack>().depth() >= CallStack::MAX_DEPTH {
        return Err(ScriptError::TooDeep(CallStack::MAX_DEPTH));
    }
    let call = resolve(world)?;
    let frame = gadget_frame(world, &call, function, CallIds::default());
    let fields = context_fields(&frame);
    world.resource_mut::<CallStack>().push(frame);

    Ok((call, fields))
}

/// Runs without the world borrowed: the controller's bindings borrow it through `host`.
fn run_in_call(
    lua: &Lua,
    host: &AnyUserData,
    call: &GadgetCall,
    fields: &ContextFields,
    function: &str,
    args: &[CallArg],
) -> Result<bool, ScriptError> {
    let nested = |error: mlua::Error| ScriptError::Nested(error.to_string());
    let key = ChunkKey::Gadget(call.controller.to_string());
    let path = controller_path(&call.controller);
    let Ok(env) = run_chunk_in_call(lua, &key, &path) else {
        return Err(ScriptError::NoController(call.controller.clone()));
    };
    let Value::Function(body) = env.raw_get::<Value>(function).map_err(nested)? else {
        return Ok(false);
    };

    let context = context_table(lua, fields, host.clone()).map_err(nested)?;
    let called = body.call::<Value>((context, Variadic::from_iter(args.iter().copied())));
    if let Err(error) = called {
        log_controller_failure(&call.controller, function, &error.to_string());
    }
    Ok(true)
}

/// Official `executeGadgetLua` context: scene, owner and gadget, the group and uid when given.
pub(crate) fn gadget_frame(
    world: &World,
    call: &GadgetCall,
    function: &str,
    ids: CallIds,
) -> CallFrame {
    CallFrame {
        scene: call.scene,
        group_id: call.group.map_or(GroupId(0), |(_, group_id)| group_id),
        group: call.group.map(|(group, _)| group),
        source: FrameSource::Gadget(call.gadget),
        uid: call.uid,
        owner_uid: world.resource::<WorldOwner>().uid,
        source_entity: ids.source,
        target_entity: ids.target,
        chunk: ChunkKey::Gadget(call.controller.to_string()),
        function: function.into(),
        trigger: None,
    }
}

fn context_fields(frame: &CallFrame) -> ContextFields {
    ContextFields {
        uid: frame.uid,
        owner_uid: Some(frame.owner_uid),
        source_entity_id: frame.source_entity,
        target_entity_id: frame.target_entity,
        group_id: frame.group_id,
    }
}

/// Official `gadget_lua_base_dir + server_script + ".lua"`.
fn controller_path(controller: &str) -> String {
    format!("Gadget/{controller}.lua")
}

/// The power-of-two throttle of `rust.md`: a broken `OnTimer` fails every second.
fn log_controller_failure(controller: &str, function: &str, error: &str) {
    static FAILURES: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());
    let mut failures = FAILURES.lock().unwrap_or_else(PoisonError::into_inner);
    let count = failures
        .entry(format!("{controller}.{function}"))
        .or_default();
    *count += 1;
    if *count == 1 || count.is_power_of_two() {
        warn!("controller {controller}.{function} failed ({count} so far): {error}");
    }
}

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GadgetLuaNotifyGroup", gadget_lua_notify_group)
}

/// Official raises `EVENT_GADGET_LUA_NOTIFY` on the context's group, the gadget as source.
fn gadget_lua_notify_group(
    cx: &mut ScriptCx,
    (param1, param2, param3): (i32, i32, i32),
) -> Result<i64, ScriptError> {
    let gadget = cx.context_gadget()?;
    let group = cx.group()?;
    let evt = ScriptEvent {
        param1: param1.into(),
        param2: param2.into(),
        param3: param3.into(),
        source_eid: cx.entity_id(gadget),
        ..ScriptEvent::default()
    };
    let event = GroupEvent::new(EventType::GadgetLuaNotify, GroupTarget::Group(group), evt);
    raise(cx.world, event);

    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::variable;
    use open_shen_world_scene::ids::InScene;

    use super::*;
    use crate::frame::CallStack;
    use crate::testing::{Harness, group_script};

    const PROBE: &str = "\
function OnClientExecuteReq(context, a, b, c)
    Record(context, a + b + c)
    ScriptLib.SetGroupVariableValue(context, 'x', a)
end
function OnTimer(context, now)
    Record(context, ScriptLib.GadgetLuaNotifyGroup(context, 1, 2, 3))
end
function Notify(context)
    Record(context, ScriptLib.GadgetLuaNotifyGroup(context, 4, 5, 6))
end
function Fail(context) error('boom') end
";

    fn harness() -> (Harness, Entity, GadgetCall) {
        let seven = group_script(
            &[("x", 0)],
            &[("EVENT_GADGET_LUA_NOTIFY", "action_notified")],
            "function action_notified(context, evt)\n\
                 Record(context, evt.param1 .. evt.param2 .. evt.param3 .. ' ' .. evt.source_eid)\n\
             end",
        );
        let mut harness = Harness::with_controllers(&[(7, &seven)], &[("probe", PROBE)]);
        let group = harness.load(7);
        let gadget = harness.gadget();
        let call = GadgetCall {
            gadget,
            scene: harness.scene,
            group: Some((group, GroupId(7))),
            uid: None,
            controller: "probe".into(),
        };
        (harness, group, call)
    }

    #[test]
    fn a_controller_call_runs_with_the_gadget_group_as_its_own() {
        let (mut harness, group, call) = harness();
        let ran = call_gadget(
            &mut harness.world,
            &call,
            "OnClientExecuteReq",
            &[1, 2, 3].map(CallArg::Int),
        );
        assert!(ran.unwrap());
        assert_eq!(harness.log(), ["7 6"]);
        assert_eq!(variable(&harness.world, group, "x"), Some(1));
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn a_missing_function_is_false_and_a_missing_script_no_controller() {
        let (mut harness, _, call) = harness();
        let ran = call_gadget(&mut harness.world, &call, "OnBeHurt", &[]);
        assert!(!ran.unwrap());
        let nowhere = GadgetCall {
            controller: "nowhere".into(),
            ..call
        };
        let error =
            call_gadget(&mut harness.world, &nowhere, "OnTimer", &[CallArg::Int(1)]).unwrap_err();
        assert!(matches!(error, ScriptError::NoController(_)), "{error}");
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn a_failing_controller_counts_as_run_and_pops_its_frame() {
        let (mut harness, _, call) = harness();
        assert!(call_gadget(&mut harness.world, &call, "Fail", &[]).unwrap());
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn gadget_lua_notify_group_raises_on_the_group_with_the_gadget_as_source() {
        let (mut harness, _, call) = harness();
        let eid = harness.world.get::<InScene>(call.gadget).unwrap().id;
        assert!(call_gadget(&mut harness.world, &call, "Notify", &[]).unwrap());
        harness.settle();
        let notified = format!("7 456 {}", i64::from(eid));
        assert_eq!(harness.log(), ["7 0".to_owned(), notified]);
    }

    #[test]
    fn gadget_lua_notify_group_without_a_group_is_minus_one() {
        let (mut harness, _, call) = harness();
        let timer = GadgetCall {
            group: None,
            ..call
        };
        assert!(call_gadget(&mut harness.world, &timer, "OnTimer", &[CallArg::Int(1)]).unwrap());
        harness.settle();
        assert_eq!(harness.log(), ["0 -1"]);
    }
}
