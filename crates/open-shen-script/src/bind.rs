use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use open_shen_ecs::prelude::*;
use open_shen_lua::host;
use open_shen_lua::mlua::{
    self, FromLuaMulti, Function, IntoLua, IntoLuaMulti, Lua, MultiValue, Table, Value,
};
use open_shen_types::GroupId;
use tracing::{debug, error, trace_span, warn};

use crate::catalogue::{self, Fallback};
use crate::cx::ScriptCx;
use crate::error::ScriptError;
use crate::frame::current_frame;

pub(crate) type Binding<A, R> = fn(&mut ScriptCx, A) -> Result<R, ScriptError>;

/// A return type with the value scripts get when the call fails.
pub trait Ret {
    fn failure() -> Self;
}

impl Ret for i64 {
    fn failure() -> Self {
        -1
    }
}

impl Ret for bool {
    fn failure() -> Self {
        false
    }
}

impl<T> Ret for Vec<T> {
    fn failure() -> Self {
        Vec::new()
    }
}

/// A value official reports as 0, not -1, when the call fails (its `uint32_t` getters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrZero(pub i64);

impl Ret for OrZero {
    fn failure() -> Self {
        Self(0)
    }
}

impl IntoLua for OrZero {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        self.0.into_lua(lua)
    }
}

/// Registers `f` as `ScriptLib.<name>`; a bad `context` or argument gets the catalogue fallback.
pub fn bind<A, R>(
    lua: &Lua,
    lib: &Table,
    name: &'static str,
    f: fn(&mut ScriptCx, A) -> Result<R, ScriptError>,
) -> mlua::Result<()>
where
    A: FromLuaMulti + 'static,
    R: Ret + IntoLuaMulti + 'static,
{
    let function = lua.create_function(move |lua, (context, args): (Value, MultiValue)| {
        let Some(context) = context_table(name, context) else {
            return fallback(lua, name);
        };

        let args = match arguments(lua, args) {
            Ok(args) => args,
            Err(error) => {
                hosted(name, &context, |world| refuse(world, name, &error));
                return fallback(lua, name);
            }
        };

        match hosted(name, &context, |world| call(world, name, f, args)) {
            Some(value) => value.into_lua_multi(lua),
            None => fallback(lua, name),
        }
    })?;
    bind_function(lib, name, function)
}

/// Never a Lua error: one would stop the rest of the action.
pub(crate) fn arguments<A: FromLuaMulti>(lua: &Lua, args: MultiValue) -> Result<A, ScriptError> {
    A::from_lua_multi(args, lua).map_err(|error| ScriptError::WrongArguments(error.to_string()))
}

pub(crate) fn context_table(name: &'static str, context: Value) -> Option<Table> {
    match context {
        Value::Table(context) => Some(context),
        other => {
            log_without_context(name, &format!("context is a {}", other.type_name()));
            None
        }
    }
}

/// Lends the world to `f`; a context kept past its call lends none.
pub(crate) fn hosted<R>(
    name: &'static str,
    context: &Table,
    f: impl FnOnce(&mut World) -> R,
) -> Option<R> {
    host(context, f)
        .inspect_err(|error| log_without_context(name, &error.to_string()))
        .ok()
}

/// What a bad argument or context gets: the value an unbound `name` would return.
pub(crate) fn fallback(lua: &Lua, name: &'static str) -> mlua::Result<MultiValue> {
    let fallback = catalogue::entry(name).map_or(Fallback::Zero, |entry| entry.fallback);
    fallback.value(lua)?.into_lua_multi(lua)
}

/// Two crates claiming one name, or a name the catalogue lacks, is a wiring bug.
pub(crate) fn bind_function(
    lib: &Table,
    name: &'static str,
    function: Function,
) -> mlua::Result<()> {
    if catalogue::entry(name).is_none() {
        let message = format!("ScriptLib.{name} is not in the catalogue");
        return Err(mlua::Error::runtime(message));
    }
    if !lib.raw_get::<Value>(name)?.is_nil() {
        return Err(mlua::Error::runtime(format!(
            "ScriptLib.{name} is bound twice"
        )));
    }
    lib.raw_set(name, function)
}

pub(crate) fn call<A, R: Ret>(
    world: &mut World,
    name: &'static str,
    f: Binding<A, R>,
    args: A,
) -> R {
    let Some(frame) = current_frame(world) else {
        error!("ScriptLib.{name} called outside a script call");
        return R::failure();
    };
    let group = frame.group_id;
    let _span = trace_span!("scriptlib", function = name, group = group.0).entered();
    let mut cx = ScriptCx { world, frame };
    match f(&mut cx, args) {
        Ok(value) => value,
        Err(error) => {
            log_failure(name, group, &error);
            R::failure()
        }
    }
}

/// Logs `error` against the calling group, for a failure found before `call` runs.
pub(crate) fn refuse(world: &World, name: &'static str, error: &ScriptError) {
    match current_frame(world) {
        Some(frame) => log_failure(name, frame.group_id, error),
        None => error!("ScriptLib.{name} called outside a script call"),
    }
}

/// The power-of-two throttle of `rust.md`, per function name.
#[derive(Default)]
pub(crate) struct BindingFailures(BTreeMap<&'static str, u32>);

impl BindingFailures {
    /// The count so far when this failure should be logged.
    fn hit(&mut self, name: &'static str) -> Option<u32> {
        let count = self.0.entry(name).or_default();
        *count += 1;
        (*count == 1 || count.is_power_of_two()).then_some(*count)
    }
}

static FAILURES: Mutex<BindingFailures> = Mutex::new(BindingFailures(BTreeMap::new()));

fn throttled(name: &'static str) -> Option<u32> {
    FAILURES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .hit(name)
}

/// `NoEntity` and `NoGroup` are `debug!`: scripts probe for members an earlier trigger removed.
pub(crate) fn log_failure(name: &'static str, group: GroupId, error: &ScriptError) {
    let Some(count) = throttled(name) else {
        return;
    };
    match error {
        ScriptError::NoEntity { .. } | ScriptError::NoGroup(_) => {
            debug!("ScriptLib.{name} in group {group}: {error} ({count} so far)");
        }
        _ => warn!("ScriptLib.{name} in group {group}: {error} ({count} so far)"),
    }
}

pub(crate) fn log_without_context(name: &'static str, reason: &str) {
    if let Some(count) = throttled(name) {
        warn!("ScriptLib.{name} without a live context: {reason} ({count} so far)");
    }
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::CurrentCall;
    use open_shen_world_group::trigger::TriggerTable;
    use open_shen_world_group::variable;

    use super::*;
    use crate::testing::{Harness, bare_vm, group_script};

    fn in_a_call() -> World {
        let mut world = World::new();
        let call = CurrentCall {
            scene: world.spawn_empty().id(),
            group: world.spawn_empty().id(),
            group_id: GroupId(7),
            uid: None,
            owner_uid: open_shen_types::Uid(1),
            source_eid: None,
            target_eid: None,
            function: "action_x".into(),
            trigger: "x".into(),
        };
        world.insert_resource(call);
        world
    }

    fn missing(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
        Err(ScriptError::NoGroup(cx.frame.group_id))
    }

    #[test]
    fn a_failing_getter_returns_minus_one() {
        assert_eq!(call(&mut in_a_call(), "GetGroupSuite", missing, ()), -1);
    }

    #[test]
    fn a_failing_list_getter_returns_an_empty_table() {
        fn list(_: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
            Err(ScriptError::TooDeep(8))
        }
        assert!(call(&mut in_a_call(), "GetSceneUidList", list, ()).is_empty());
    }

    #[test]
    fn a_failing_check_returns_false() {
        fn check(_: &mut ScriptCx, (): ()) -> Result<bool, ScriptError> {
            Err(ScriptError::TooDeep(8))
        }
        assert!(!call(&mut in_a_call(), "IsGroupDead", check, ()));
    }

    #[test]
    fn a_call_outside_any_script_call_returns_its_failure() {
        fn fine(_: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
            Ok(0)
        }
        assert_eq!(call(&mut World::new(), "GetGroupSuite", fine, ()), -1);
    }

    #[test]
    fn binding_errors_are_logged_on_powers_of_two() {
        let mut failures = BindingFailures::default();
        let logged: Vec<u32> = (0..9)
            .filter_map(|_| failures.hit("RefreshGroup"))
            .collect();
        assert_eq!(logged, [1, 2, 4, 8]);
        assert_eq!(failures.hit("GoToGroupSuite"), Some(1));
    }

    #[test]
    fn a_name_outside_the_catalogue_is_refused() {
        let vm = bare_vm();
        let lib = vm.lua().create_table().unwrap();
        let function = vm.lua().create_function(|_, ()| Ok(0)).unwrap();
        let error = bind_function(&lib, "NotAScriptLibName", function).unwrap_err();
        assert!(error.to_string().contains("NotAScriptLibName"), "{error}");
    }

    #[test]
    fn a_binding_reads_the_frame_not_the_context_table() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_redirect")],
            "function action_redirect(context, evt)\n\
                 context.group_id = 99\n\
                 Record(context, ScriptLib.GetContextGroupId(context))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["99 7"]);
    }

    #[test]
    fn a_failing_status_binding_returns_minus_one() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_set")],
            "function action_set(context, evt)\n\
                 Record(context, ScriptLib.SetGroupVariableValue(context, 'undeclared', 1))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 -1"]);
    }

    fn run_action(body: &str) -> (Harness, Entity) {
        let script = group_script(
            &[("x", 0)],
            &[("EVENT_LUA_NOTIFY", "action_bad")],
            &format!("function action_bad(context, evt)\n{body}\nRecord(context, 'after')\nend"),
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        (harness, group)
    }

    #[test]
    fn a_wrong_argument_type_returns_the_fallback_and_the_action_continues() {
        let (mut harness, group) = run_action(
            "Record(context, ScriptLib.SetGroupVariableValue(context, 'x', {}))\n\
             Record(context, ScriptLib.IsGroupDead(context, 'seven'))\n\
             Record(context, ScriptLib.GetRegionEntityCount(context, 5))\n\
             Record(context, ScriptLib.GetPosByEntityId(context, {}).x == 0)",
        );
        assert_eq!(
            harness.log(),
            ["7 0", "7 false", "7 -1", "7 true", "7 after"]
        );
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
    }

    #[test]
    fn a_missing_argument_returns_the_fallback_and_the_action_continues() {
        let (mut harness, _) = run_action(
            "Record(context, ScriptLib.GetGroupVariableValue(context))\n\
             Record(context, ScriptLib.ExecuteGroupLua(context, 8))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 0", "7 after"]);
    }

    #[test]
    fn a_context_that_is_not_a_table_returns_the_fallback() {
        let (mut harness, _) = run_action(
            "Record(context, ScriptLib.GetGroupSuite(nil, 7))\n\
             Record(context, ScriptLib.IsGroupDead(5, 7))\n\
             Record(context, ScriptLib.ExecuteGroupLua('x', 8, 'Sum', {}))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 false", "7 0", "7 after"]);
    }

    #[test]
    fn a_context_kept_past_its_call_returns_the_fallback_and_the_action_continues() {
        let script = group_script(
            &[("x", 0)],
            &[
                ("EVENT_LUA_NOTIFY", "action_keep"),
                ("EVENT_TIMER_EVENT", "action_reuse"),
            ],
            "function action_keep(context, evt) kept = context end\n\
             function action_reuse(context, evt)\n\
                 Record(context, ScriptLib.SetGroupVariableValue(kept, 'x', 5))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        let timer = open_shen_world_group::consts::EventType::TimerEvent;
        harness.raise(group, timer, Default::default());
        assert_eq!(harness.log(), ["7 0"]);
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("action_reuse").unwrap().count, 1);
    }
}
