use std::panic::{self, AssertUnwindSafe};

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{
    self, AnyUserData, IntoLuaMulti, Lua, MultiValue, Table, Value, Variadic,
};
use open_shen_lua::{ChunkKey, ENVS_REGISTRY, HOST_KEY};
use open_shen_types::GroupId;
use open_shen_world_group::group::{Group, GroupLife};
use open_shen_world_group::{find_group, find_or_load_group};
use tracing::error;

use crate::bind::{
    arguments, bind_function, context_table, fallback, hosted, log_failure, log_without_context,
    refuse,
};
use crate::error::ScriptError;
use crate::frame::{CallFrame, CallStack, FrameSource, current_frame};

/// Official `internalExecuteGroupLua` passes at most three unsigned params.
const MAX_PARAMS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// `ExecuteGroupLua`: official `Scene::findGroup`, which loads a registered group.
    Loaded,
    /// `ExecuteActiveGroupLua`: official `getActiveGroup`.
    Active,
}

/// `(group_id, func_name, {params})` after `context`.
type Args = (u32, String, Option<Table>);

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    for (name, target) in [
        ("ExecuteGroupLua", Target::Loaded),
        ("ExecuteActiveGroupLua", Target::Active),
    ] {
        let call = Call { name, target };
        let function = lua.create_function(move |lua, (context, args): (Value, MultiValue)| {
            let Some(context) = context_table(name, context) else {
                return fallback(lua, name);
            };

            let (group_id, function, params) = match arguments::<Args>(lua, args) {
                Ok(args) => args,
                Err(error) => {
                    hosted(name, &context, |world| refuse(world, name, &error));
                    return fallback(lua, name);
                }
            };

            match execute(lua, &context, call, GroupId(group_id), &function, params) {
                Ok(value) => value.into_lua_multi(lua),
                Err(error) => {
                    log_without_context(name, &error.to_string());
                    fallback(lua, name)
                }
            }
        })?;
        bind_function(lib, name, function)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Call {
    name: &'static str,
    target: Target,
}

/// Runs `function(context, prev_context, params...)` of another group now, as official does.
fn execute(
    lua: &Lua,
    context: &Table,
    call: Call,
    group_id: GroupId,
    function: &str,
    params: Option<Table>,
) -> mlua::Result<i64> {
    // Held here: the target gets `context` as `prev_context` and may clear its host key.
    let host: AnyUserData = context.raw_get(HOST_KEY)?;
    let entered =
        host.borrow_mut_scoped(|world: &mut World| enter(world, call, group_id, function))?;
    let caller = match entered {
        Entered::Pushed(caller) => caller,
        Entered::Refused(value) => return Ok(value),
    };
    let called = panic::catch_unwind(AssertUnwindSafe(|| {
        call_target(lua, context, &host, group_id, function, params)
    }));
    host.borrow_mut_scoped(|world: &mut World| {
        world.resource_mut::<CallStack>().pop();
        let called = called.unwrap_or_else(|payload| panic::resume_unwind(payload));
        called.unwrap_or_else(|error| {
            log_failure(call.name, caller, &error);
            -1
        })
    })
}

enum Entered {
    /// The caller's group id, for the failure log.
    Pushed(GroupId),
    Refused(i64),
}

/// Pushes the nested frame, or says what Lua gets instead.
fn enter(world: &mut World, call: Call, group_id: GroupId, function: &str) -> Entered {
    let Some(caller) = current_frame(world) else {
        error!("ScriptLib.{} called outside a script call", call.name);
        return Entered::Refused(-1);
    };
    let group = match call.target {
        Target::Loaded => find_or_load_group(world, caller.scene, group_id),
        Target::Active => find_group(world, caller.scene, group_id).filter(|group| {
            world
                .get::<Group>(*group)
                .is_some_and(|held| held.life == GroupLife::Active)
        }),
    };
    let depth = world.get_resource_or_init::<CallStack>().depth();
    let refused = if depth >= CallStack::MAX_DEPTH {
        Some(ScriptError::TooDeep(CallStack::MAX_DEPTH))
    } else if group.is_none() {
        Some(ScriptError::NoGroup(group_id))
    } else {
        None
    };
    if let Some(error) = refused {
        log_failure(call.name, caller.group_id, &error);
        return Entered::Refused(-1);
    }
    let frame = CallFrame {
        group_id,
        group,
        source: FrameSource::Nested,
        source_entity: None,
        target_entity: None,
        chunk: ChunkKey::Group(group_id),
        function: function.into(),
        trigger: None,
        ..caller
    };
    world.resource_mut::<CallStack>().push(frame);
    Entered::Pushed(caller.group_id)
}

/// Runs without the world borrowed: the target's bindings borrow it through the passed host.
fn call_target(
    lua: &Lua,
    context: &Table,
    host: &AnyUserData,
    group_id: GroupId,
    function: &str,
    params: Option<Table>,
) -> Result<i64, ScriptError> {
    let nested = |error: mlua::Error| ScriptError::Nested(error.to_string());
    let params: Vec<u32> = match params {
        Some(params) => params
            .sequence_values()
            .collect::<mlua::Result<_>>()
            .map_err(nested)?,
        None => Vec::new(),
    };
    if params.len() > MAX_PARAMS {
        return Err(ScriptError::BadArgument {
            name: "params",
            message: format!("{} params, at most {MAX_PARAMS}", params.len()),
        });
    }
    let no_function = || ScriptError::NoFunction {
        group_id,
        function: function.to_owned(),
    };
    let envs: Table = lua.named_registry_value(ENVS_REGISTRY).map_err(nested)?;
    let key = format!("{:?}", ChunkKey::Group(group_id));
    let Some(env) = envs.raw_get::<Option<Table>>(key).map_err(nested)? else {
        return Err(no_function());
    };
    let Value::Function(body) = env.raw_get::<Value>(function).map_err(nested)? else {
        return Err(no_function());
    };
    let fresh = target_context(lua, context, host, group_id).map_err(nested)?;
    let value: Value = body
        .call((fresh, context.clone(), Variadic::from_iter(params)))
        .map_err(nested)?;
    Ok(match value {
        Value::Integer(value) => value,
        Value::Number(value) if value.fract() == 0.0 => value as i64,
        _ => 0,
    })
}

/// Official builds a fresh context: the caller's uid and owner, no source or target entity.
fn target_context(
    lua: &Lua,
    caller: &Table,
    host: &AnyUserData,
    group_id: GroupId,
) -> mlua::Result<Table> {
    let context = lua.create_table()?;
    for key in ["uid", "owner_uid"] {
        context.raw_set(key, caller.raw_get::<Value>(key)?)?;
    }
    context.raw_set(HOST_KEY, host)?;
    context.raw_set("source_entity_id", 0)?;
    context.raw_set("target_entity_id", 0)?;
    context.raw_set("group_id", group_id.0)?;
    Ok(context)
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::variable;

    use super::*;
    use crate::testing::{Harness, group_script};

    fn caller(call: &str) -> String {
        group_script(
            &[("x", 0)],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!("function action_call(context, evt)\n{call}\nend"),
        )
    }

    const TARGET: &str = "\
function Sum(context, prev_context, a, b) return a + b end
function Who(context, prev_context) Record(prev_context, context.group_id) return 0 end
function Set(context, prev_context) ScriptLib.SetGroupVariableValue(context, 'x', 4) return 0 end
function Recurse(context, prev_context, n)
    Record(context, n)
    return ScriptLib.ExecuteGroupLua(context, 8, 'Recurse', { n + 1 })
end
function Fail(context, prev_context) error('boom') end
function Unhook(context, prev_context) prev_context.__open_shen_host = nil return 0 end
";

    fn run(call: &str) -> (Harness, Entity, Entity) {
        let caller = caller(call);
        let target = group_script(&[("x", 0)], &[], TARGET);
        let mut harness = Harness::new(&[(7, &caller), (8, &target)]);
        let seven = harness.load(7);
        let eight = harness.load(8);
        harness.notify(seven);
        (harness, seven, eight)
    }

    #[test]
    fn execute_group_lua_runs_the_target_and_returns_its_result() {
        let (mut harness, ..) =
            run("Record(context, ScriptLib.ExecuteGroupLua(context, 8, 'Sum', { 1, 2 }))");
        assert_eq!(harness.log(), ["7 3"]);
    }

    #[test]
    fn execute_group_lua_passes_the_caller_context_as_prev_context() {
        let (mut harness, ..) = run("ScriptLib.ExecuteGroupLua(context, 8, 'Who', {})");
        assert_eq!(harness.log(), ["7 8"]);
    }

    #[test]
    fn bindings_inside_a_nested_call_see_the_target_group() {
        let (harness, seven, eight) = run("ScriptLib.ExecuteGroupLua(context, 8, 'Set', {})\n\
             ScriptLib.SetGroupVariableValue(context, 'x', 1)");
        assert_eq!(variable(&harness.world, eight, "x"), Some(4));
        assert_eq!(variable(&harness.world, seven, "x"), Some(1));
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn nesting_past_the_depth_limit_returns_minus_one() {
        let (mut harness, ..) =
            run("Record(context, ScriptLib.ExecuteGroupLua(context, 8, 'Recurse', { 1 }))");
        let log = harness.log();
        let depth = CallStack::MAX_DEPTH;
        assert_eq!(log.len(), depth + 1, "{log:?}");
        assert_eq!(log[depth - 1], format!("8 {depth}"));
        assert_eq!(log[depth], "7 -1");
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn execute_group_lua_on_a_missing_group_returns_minus_one() {
        let (mut harness, ..) =
            run("Record(context, ScriptLib.ExecuteGroupLua(context, 9, 'Sum', { 1, 2 }))");
        assert_eq!(harness.log(), ["7 -1"]);
    }

    /// Official returns 3 on the first call too; 046 loads the chunk only after the call.
    #[test]
    fn execute_group_lua_loads_a_registered_group_and_runs_it_from_the_next_call() {
        let caller =
            caller("Record(context, ScriptLib.ExecuteGroupLua(context, 9, 'Sum', { 1, 2 }))");
        let target = group_script(&[], &[], TARGET);
        let mut harness = Harness::new(&[(7, &caller), (9, &target)]);
        let seven = harness.load(7);
        harness.notify(seven);
        harness.notify(seven);
        assert_eq!(harness.log(), ["7 -1", "7 3"]);
    }

    #[test]
    fn a_missing_or_failing_target_function_returns_minus_one() {
        let (mut harness, ..) = run(
            "Record(context, ScriptLib.ExecuteGroupLua(context, 8, 'Nope', {}))\n\
             Record(context, ScriptLib.ExecuteGroupLua(context, 8, 'Fail', {}))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 -1"]);
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn a_target_clearing_the_caller_host_still_pops_its_frame() {
        let (harness, ..) = run("ScriptLib.ExecuteGroupLua(context, 8, 'Unhook', {})");
        assert_eq!(harness.world.resource::<CallStack>().depth(), 0);
    }

    #[test]
    fn more_than_three_params_return_minus_one() {
        let (mut harness, ..) =
            run("Record(context, ScriptLib.ExecuteGroupLua(context, 8, 'Sum', { 1, 2, 3, 4 }))");
        assert_eq!(harness.log(), ["7 -1"]);
    }
}
