//! `ScriptLib` functions server plugins define, bound beside the catalogue's.

use std::collections::BTreeSet;
use std::sync::{PoisonError, RwLock};

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use tracing::{error, trace_span};

use crate::bind::cx::ScriptCx;
use crate::bind::{Ret, bind_function, context_table, hosted, log_failure};
use crate::call::current_frame;
use crate::error::ScriptError;

/// Fixed before the first world starts, since every `Vm` binds them as it is built.
static PLUGIN_NAMES: RwLock<BTreeSet<&'static str>> = RwLock::new(BTreeSet::new());

/// What answers scene Lua calling a plugin's function, given its name and arguments.
pub type PluginFunction =
    fn(&Lua, &mut ScriptCx, &'static str, MultiValue) -> Result<MultiValue, ScriptError>;

/// Plugin functions answer nothing when they fail.
impl Ret for MultiValue {
    fn failure() -> Self {
        MultiValue::new()
    }
}

/// Lets `bind_function` take `names`, which server plugins define.
pub fn allow_plugin_names(names: impl IntoIterator<Item = &'static str>) {
    PLUGIN_NAMES
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(names);
}

pub(crate) fn is_plugin_name(name: &str) -> bool {
    PLUGIN_NAMES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(name)
}

/// Binds every name plugins define as `ScriptLib.<name>`, each answered by `answer`.
pub fn bind_plugin_functions(lua: &Lua, lib: &Table, answer: PluginFunction) -> mlua::Result<()> {
    let names: Vec<&'static str> = PLUGIN_NAMES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .copied()
        .collect();

    for name in names {
        let function = lua.create_function(move |lua, (context, args): (Value, MultiValue)| {
            let Some(context) = context_table(name, context) else {
                return Ok(MultiValue::failure());
            };

            Ok(hosted(name, &context, |world| {
                call(lua, world, name, answer, args)
            }))
        })?;

        bind_function(lib, name, function)?;
    }

    Ok(())
}

fn call(
    lua: &Lua,
    world: &mut World,
    name: &'static str,
    answer: PluginFunction,
    args: MultiValue,
) -> MultiValue {
    let Some(frame) = current_frame(world) else {
        error!("ScriptLib.{name} called outside a script call");
        return MultiValue::failure();
    };

    let group = frame.group_id;
    let _span = trace_span!("scriptlib", function = name, group = group.0).entered();
    let mut cx = ScriptCx { world, frame };
    answer(lua, &mut cx, name, args).unwrap_or_else(|error| {
        log_failure(name, group, &error);
        MultiValue::failure()
    })
}

#[cfg(test)]
mod tests {
    use open_shen_lua::{LuaError, Vm};
    use open_shen_world_group::VmInstallers;

    use super::*;
    use crate::testing::{Harness, group_script};
    use crate::{install_error, script_lib};

    /// The integers summed, plus the calling group's id.
    fn sum(
        _: &Lua,
        cx: &mut ScriptCx,
        _: &'static str,
        args: MultiValue,
    ) -> Result<MultiValue, ScriptError> {
        let sum: i64 = args.iter().filter_map(Value::as_integer).sum();
        let group = i64::from(cx.frame.group_id.0);

        Ok(MultiValue::from_vec(vec![Value::Integer(sum + group)]))
    }

    fn refuse(
        _: &Lua,
        _: &mut ScriptCx,
        name: &'static str,
        _: MultiValue,
    ) -> Result<MultiValue, ScriptError> {
        Err(ScriptError::Plugin(format!("{name} is not loaded here")))
    }

    fn install_sum(vm: &mut Vm) -> Result<(), LuaError> {
        let lib = script_lib(vm.lua()).map_err(install_error)?;
        bind_plugin_functions(vm.lua(), &lib, sum).map_err(install_error)
    }

    fn install_refuse(vm: &mut Vm) -> Result<(), LuaError> {
        let lib = script_lib(vm.lua()).map_err(install_error)?;
        bind_plugin_functions(vm.lua(), &lib, refuse).map_err(install_error)
    }

    fn calling(name: &str) -> String {
        group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_call")],
            &format!(
                "function action_call(context, evt)\n\
                     Record(context, ScriptLib.{name}(context, 2, 3))\n\
                 end"
            ),
        )
    }

    #[test]
    fn scene_lua_reaches_a_plugin_function_with_its_group() {
        allow_plugin_names(["PluginTestSum"]);
        let script = calling("PluginTestSum");
        let mut harness = Harness::new(&[(7, &script)]);
        harness
            .world
            .resource_mut::<VmInstallers>()
            .0
            .push(install_sum);

        let group = harness.load(7);
        harness.notify(group);

        assert_eq!(harness.log(), ["7 12"]);
    }

    #[test]
    fn a_plugin_function_that_fails_answers_nothing() {
        allow_plugin_names(["PluginTestRefuse"]);
        let script = calling("PluginTestRefuse");
        let mut harness = Harness::new(&[(7, &script)]);
        harness
            .world
            .resource_mut::<VmInstallers>()
            .0
            .push(install_refuse);

        let group = harness.load(7);
        harness.notify(group);

        assert_eq!(harness.log(), ["7 nil"]);
    }
}
