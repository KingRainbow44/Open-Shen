pub(crate) mod cx;
pub(crate) mod plugin;

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use open_shen_ecs::prelude::*;
use open_shen_lua::host;
use open_shen_lua::mlua::{
    self, FromLuaMulti, Function, IntoLua, IntoLuaMulti, Lua, MultiValue, Table, Value,
};
use open_shen_types::GroupId;
use tracing::{debug, error, trace_span, warn};

use crate::bind::cx::ScriptCx;
use crate::call::current_frame;
use crate::catalogue;
use crate::error::ScriptError;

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

/// `void` functions: scripts get nothing back, failed or not.
impl Ret for () {
    fn failure() -> Self {}
}

impl Ret for bool {
    fn failure() -> Self {
        false
    }
}

/// Fails with 0.0 as `GetRegionalPlayVarValue` does.
///
/// `GetGadgetHpPercent` fails with -1.0.
impl Ret for f32 {
    fn failure() -> Self {
        0.0
    }
}

impl Ret for String {
    fn failure() -> Self {
        String::new()
    }
}

impl<T> Ret for Vec<T> {
    fn failure() -> Self {
        Vec::new()
    }
}

/// A value reported as 0, not -1, when the call fails (the `uint32_t` getters).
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

/// Registers `f` as `ScriptLib.<name>`.
///
/// A bad `context` or argument gets `R::failure()`.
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
            return Ok(R::failure());
        };
        let args = arguments(lua, args);

        Ok(hosted(name, &context, |world| call(world, name, f, args)))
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

/// Lends the world to `f`.
///
/// A context kept past its call lends none and gets `R::failure()`.
pub(crate) fn hosted<R: Ret>(
    name: &'static str,
    context: &Table,
    f: impl FnOnce(&mut World) -> R,
) -> R {
    host(context, f).unwrap_or_else(|error| {
        log_without_context(name, &error.to_string());
        R::failure()
    })
}

/// Two crates claiming one name, or a name neither the catalogue nor a plugin holds, is a bug.
pub fn bind_function(lib: &Table, name: &'static str, function: Function) -> mlua::Result<()> {
    if catalogue::entry(name).is_none() && !plugin::is_plugin_name(name) {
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
    args: Result<A, ScriptError>,
) -> R {
    let Some(frame) = current_frame(world) else {
        error!("ScriptLib.{name} called outside a script call");
        return R::failure();
    };

    let group = frame.group_id;
    let _span = trace_span!("scriptlib", function = name, group = group.0).entered();
    let mut cx = ScriptCx { world, frame };
    match args.and_then(|args| f(&mut cx, args)) {
        Ok(value) => value,
        Err(error) => {
            log_failure(name, group, &error);
            R::failure()
        }
    }
}

/// Logs `error` against the calling group, for a failure found before `call` runs.
pub(crate) fn refuse<R: Ret>(world: &World, name: &'static str, error: &ScriptError) -> R {
    match current_frame(world) {
        Some(frame) => log_failure(name, frame.group_id, error),
        None => error!("ScriptLib.{name} called outside a script call"),
    }
    R::failure()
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
    use open_shen_world_group::consts::EventType;
    use open_shen_world_group::event::trigger::TriggerTable;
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
        assert_eq!(call(&mut in_a_call(), "GetGroupSuite", missing, Ok(())), -1);
    }

    #[test]
    fn a_failing_list_getter_returns_an_empty_table() {
        fn list(_: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
            Err(ScriptError::TooDeep(8))
        }
        assert!(call(&mut in_a_call(), "GetSceneUidList", list, Ok(())).is_empty());
    }

    #[test]
    fn a_failing_check_returns_false() {
        fn check(_: &mut ScriptCx, (): ()) -> Result<bool, ScriptError> {
            Err(ScriptError::TooDeep(8))
        }
        assert!(!call(&mut in_a_call(), "IsGroupDead", check, Ok(())));
    }

    #[test]
    fn a_failing_float_getter_returns_0() {
        fn float(_: &mut ScriptCx, (): ()) -> Result<f32, ScriptError> {
            Err(ScriptError::TooDeep(8))
        }
        let value = call(&mut in_a_call(), "GetRegionalPlayVarValue", float, Ok(()));
        assert_eq!(value.to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn a_call_outside_any_script_call_returns_its_failure() {
        fn fine(_: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
            Ok(0)
        }
        assert_eq!(call(&mut World::new(), "GetGroupSuite", fine, Ok(())), -1);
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
    fn a_wrong_argument_type_returns_the_failure_and_the_action_continues() {
        let (mut harness, group) = run_action(
            "Record(context, ScriptLib.SetGroupVariableValue(context, 'x', {}))\n\
             Record(context, ScriptLib.IsGroupDead(context, 'seven'))\n\
             Record(context, ScriptLib.GetRegionEntityCount(context, 5))\n\
             Record(context, ScriptLib.GetPosByEntityId(context, {}).x == 0)",
        );
        assert_eq!(
            harness.log(),
            ["7 -1", "7 false", "7 0", "7 true", "7 after"]
        );
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
    }

    #[test]
    fn a_missing_argument_returns_the_failure_and_the_action_continues() {
        let (mut harness, _) = run_action(
            "Record(context, ScriptLib.GetGroupVariableValue(context))\n\
             Record(context, ScriptLib.ExecuteGroupLua(context, 8))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 -1", "7 after"]);
    }

    #[test]
    fn a_context_that_is_not_a_table_returns_the_failure() {
        let (mut harness, _) = run_action(
            "Record(context, ScriptLib.GetGroupSuite(nil, 7))\n\
             Record(context, ScriptLib.IsGroupDead(5, 7))\n\
             Record(context, ScriptLib.ExecuteGroupLua('x', 8, 'Sum', {}))",
        );
        assert_eq!(harness.log(), ["7 -1", "7 false", "7 -1", "7 after"]);
    }

    #[test]
    fn a_context_kept_past_its_call_returns_the_failure_and_the_action_continues() {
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
        let timer = EventType::TimerEvent;
        harness.raise(group, timer, Default::default());
        assert_eq!(harness.log(), ["7 -1"]);
        assert_eq!(variable(&harness.world, group, "x"), Some(0));
        let table = harness.world.get::<TriggerTable>(group).unwrap();
        assert_eq!(table.slot("action_reuse").unwrap().count, 1);
    }
}
