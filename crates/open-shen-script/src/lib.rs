//! The `ScriptLib` table group Lua calls, and the binding API every script crate builds on.

mod bind;
mod call;
pub mod catalogue;
mod error;
mod fns;
#[cfg(test)]
mod testing;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_lua::{LuaError, Vm};
use open_shen_world_group::VmInstallers;

pub use bind::cx::ScriptCx;
pub use bind::plugin::{PluginFunction, allow_plugin_names, bind_plugin_functions};
pub use bind::{OrZero, Ret, bind, bind_function};
pub use call::gadget::{GadgetCall, MonsterCall, call_gadget, call_gadget_in_call, call_monster};
pub use call::{CallFrame, CallStack, FrameSource, call_lib, current_frame};
pub use error::ScriptError;
pub use fns::refresh_group;

const SCRIPT_LIB: &str = "ScriptLib";

pub const PLUGIN: Plugin = Plugin { name: "script", api: 1, build };

fn build(r: &mut Registrar) {
    r.add(open_shen_world_group::PLUGIN);
    r.init_world(init);
    r.on_event(fns::on_cut_scene_ended);
    r.on_event(fns::on_chain_level_changed);
    r.on_intent(call::ability::execute);
}

fn init(world: &mut World, _: &WorldInit) {
    world.init_resource::<CallStack>();
    world.init_resource::<fns::LevelTagCooldown>();
    world.resource_mut::<VmInstallers>().0.push(install);
}

/// The `ScriptLib` global the core's installer created.
///
/// Binding crates install after it.
pub fn script_lib(lua: &Lua) -> mlua::Result<Table> {
    lua.globals().raw_get(SCRIPT_LIB)
}

fn install(vm: &mut Vm) -> Result<(), LuaError> {
    let lib = catalogue::stub::new_script_lib(vm.lua()).map_err(install_error)?;
    fns::install(vm.lua(), &lib).map_err(install_error)?;

    vm.install_global(SCRIPT_LIB, Value::Table(lib))
}

fn install_error(error: mlua::Error) -> LuaError {
    LuaError::Runtime {
        path: SCRIPT_LIB.into(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Harness, bare_vm, group_script};

    #[test]
    fn binding_a_name_twice_fails_the_install_naming_it() {
        let vm = bare_vm();
        let lib = script_lib(vm.lua()).unwrap();
        let error = fns::install(vm.lua(), &lib).unwrap_err().to_string();
        assert!(error.contains("ScriptLib.PrintContextLog"), "{error}");
        assert!(error.contains("bound twice"), "{error}");
    }

    #[test]
    fn a_name_whose_binding_crate_is_absent_is_a_stub() {
        let script = group_script(
            &[],
            &[("EVENT_LUA_NOTIFY", "action_home")],
            "function action_home(context, evt)\n\
                 Record(context, ScriptLib.StartHomeGallery(context, 1))\n\
                 Record(context, ScriptLib.StartHomeGallery(context, 1))\n\
             end",
        );
        let mut harness = Harness::new(&[(7, &script)]);
        let group = harness.load(7);
        harness.notify(group);
        assert_eq!(harness.log(), ["7 0", "7 0"]);
        assert!(!catalogue::stub::first_stub("StartHomeGallery"));
    }
}
