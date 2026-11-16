use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use mlua::{Function, Lua, LuaOptions, MultiValue, StdLib, Table, Value};
use tracing::{debug, warn};

use crate::cache::ScriptCache;
use crate::error::BudgetExhausted;

#[derive(Clone, Copy)]
pub struct ConstTable {
    /// `"EventType"`.
    pub name: &'static str,
    pub members: &'static [(&'static str, i64)],
}

/// Constant tables come from the crates that own their values; this one knows none.
#[derive(Default)]
pub struct SandboxSpec {
    pub constants: Vec<ConstTable>,
}

/// Value an unknown constant member reads as; ScriptLib must treat it as invalid.
pub const UNKNOWN_CONSTANT: i64 = -1;

/// The state with only the libraries scripts use, its globals forming the base table.
pub(crate) fn new_state(spec: &SandboxSpec) -> mlua::Result<Lua> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    LazyLock::force(&PROCESS_START);
    let globals = lua.globals();
    for name in ["load", "loadstring", "dofile", "loadfile", "collectgarbage"] {
        globals.raw_set(name, Value::Nil)?;
    }
    globals
        .get::<Table>("string")?
        .raw_set("dump", Value::Nil)?;

    let pow = lua.create_function(|_, (base, exponent): (f64, f64)| Ok(base.powf(exponent)))?;
    globals.get::<Table>("math")?.raw_set("pow", pow)?;

    let os = lua.create_table()?;
    os.raw_set("time", lua.create_function(|_, ()| Ok(unix_seconds()))?)?;
    os.raw_set(
        "clock",
        lua.create_function(|_, ()| Ok(PROCESS_START.elapsed().as_secs_f64()))?,
    )?;
    globals.raw_set("os", os)?;
    globals.raw_set("print", lua.create_function(print)?)?;

    for constants in &spec.constants {
        globals.raw_set(constants.name, const_table(&lua, constants)?)?;
    }
    Ok(lua)
}

static PROCESS_START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

fn print(lua: &Lua, values: MultiValue) -> mlua::Result<()> {
    let chunk = lua
        .inspect_stack(1, |debug| {
            debug.source().short_src.map(|name| name.into_owned())
        })
        .flatten()
        .unwrap_or_default();
    let mut text = Vec::with_capacity(values.len());
    for value in values {
        text.push(value.to_string()?);
    }
    debug!("{chunk}: {}", text.join("\t"));
    Ok(())
}

/// One warning per process for each unknown `Table.member`.
static WARNED_CONSTANTS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn const_table(lua: &Lua, constants: &ConstTable) -> mlua::Result<Table> {
    let table = lua.create_table_from(constants.members.iter().copied())?;
    let name = constants.name;
    let unknown = lua.create_function(move |_, (_, member): (Table, Value)| {
        let member = format!("{name}.{}", member.to_string()?);
        let mut warned = WARNED_CONSTANTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !warned.contains(&member) {
            warn!("unknown constant {member} reads as {UNKNOWN_CONSTANT}");
            warned.insert(member);
        }
        Ok(UNKNOWN_CONSTANT)
    })?;
    let meta = lua.create_table()?;
    meta.raw_set("__index", unknown)?;
    table.set_metatable(Some(meta))?;
    Ok(table)
}

/// Lua side of `require`: the loaded set lives in the closure, so it dies with the environment.
const BIND_REQUIRE: &str = r#"
local load_module = ...
return function(env)
    local loaded = {}
    return function(name)
        if loaded[name] then return end
        loaded[name] = true
        load_module(env, name)
    end
end
"#;

/// `function(env) -> require`, where `require "<name>"` runs `Common/<name>.lua` in `env`.
pub(crate) fn require_binder(lua: &Lua, cache: Arc<ScriptCache>) -> mlua::Result<Function> {
    let load_module = lua.create_function(move |lua, (env, name): (Table, String)| {
        let script = cache
            .get(&format!("Common/{name}.lua"))
            .map_err(mlua::Error::external)?;
        script.load(lua, &env)?.call::<()>(())
    })?;
    lua.load(BIND_REQUIRE)
        .set_name("=open_shen.require")
        .call(load_module)
}

/// Rethrows from a failed `pcall` once the budget is spent, so a caught hook error still aborts.
const GUARD_PROTECTED_CALLS: &str = r#"
local pcall, xpcall, check_budget = ...
local function checked(ok, ...)
    if not ok then check_budget() end
    return ok, ...
end
return function(...) return checked(pcall(...)) end,
    function(...) return checked(xpcall(...)) end
"#;

pub(crate) fn guard_protected_calls(lua: &Lua, budget: Arc<AtomicI64>) -> mlua::Result<()> {
    let check_budget = lua.create_function(move |_, ()| {
        if budget.load(Ordering::Relaxed) < 0 {
            return Err(mlua::Error::external(BudgetExhausted));
        }
        Ok(())
    })?;
    let globals = lua.globals();
    let (pcall, xpcall): (Function, Function) = lua
        .load(GUARD_PROTECTED_CALLS)
        .set_name("=open_shen.pcall")
        .call((
            globals.raw_get::<Function>("pcall")?,
            globals.raw_get::<Function>("xpcall")?,
            check_budget,
        ))?;
    globals.raw_set("pcall", pcall)?;
    globals.raw_set("xpcall", xpcall)
}

/// A chunk environment: its globals stay in it, reads fall through to the base table.
pub(crate) fn new_env(lua: &Lua, env_meta: &Table, bind_require: &Function) -> mlua::Result<Table> {
    let env = lua.create_table()?;
    env.set_metatable(Some(env_meta.clone()))?;
    env.raw_set("require", bind_require.call::<Function>(env.clone())?)?;
    env.raw_set("_G", env.clone())?;
    Ok(env)
}

#[cfg(test)]
mod tests {
    use mlua::Value;

    use super::*;
    use crate::vm::{ChunkKey, Vm, VmLimits, test_vm};
    use crate::{LuaError, ScriptCache};

    const COMMON: [(&str, &str); 2] = [
        (
            "Common/V3_0/Appender.lua",
            "loads = (loads or 0) + 1\n\
             table.insert(triggers, { config_id = 9, name = \"APPENDED\" })",
        ),
        ("Common/Helper.lua", "function helper() return 7 end"),
    ];

    fn probe(source: &str) -> Value {
        let path = "Gadget/probe.lua";
        let mut sources = vec![(path, source)];
        sources.extend(COMMON);
        let mut vm = test_vm(&sources);
        let reader = vm
            .load_chunk(ChunkKey::Gadget("probe".into()), path)
            .unwrap();
        reader.opt::<Value>("result").unwrap().unwrap_or(Value::Nil)
    }

    #[test]
    fn io_os_execute_and_load_are_absent_from_the_sandbox() {
        let result = probe(
            "result = io == nil and os.execute == nil and load == nil and loadstring == nil \
             and dofile == nil and loadfile == nil and require ~= nil and package == nil \
             and debug == nil and coroutine == nil and type(os.time()) == 'number'",
        );
        assert_eq!(result, Value::Boolean(true));
    }

    #[test]
    fn string_dump_and_collectgarbage_are_absent_from_the_sandbox() {
        let result = probe("result = string.dump == nil and collectgarbage == nil");
        assert_eq!(result, Value::Boolean(true));
    }

    #[test]
    fn math_pow_matches_the_exponent_operator() {
        let result = probe(
            "result = math.pow(2, 10) == 2 ^ 10 and math.pow(10, -2) == 10 ^ -2 \
             and math.pow(1.5, 0.5) == 1.5 ^ 0.5",
        );
        assert_eq!(result, Value::Boolean(true));
    }

    #[test]
    fn an_unknown_constant_member_reads_as_unknown_constant() {
        let spec = SandboxSpec {
            constants: vec![ConstTable {
                name: "EventType",
                members: &[("EVENT_ENTER_REGION", 4)],
            }],
        };
        let path = "Gadget/probe.lua";
        let cache = ScriptCache::compile([(
            path.to_owned(),
            b"known = EventType.EVENT_ENTER_REGION; unknown = EventType.EVENT_NOT_YET".to_vec(),
        )]);
        let mut vm = Vm::new(Arc::new(cache), &spec, VmLimits::default()).unwrap();
        let reader = vm
            .load_chunk(ChunkKey::Gadget("probe".into()), path)
            .unwrap();
        assert_eq!(reader.req::<i64>("known").unwrap(), 4);
        assert_eq!(reader.req::<i64>("unknown").unwrap(), UNKNOWN_CONSTANT);
    }

    #[test]
    fn globals_of_one_group_are_invisible_to_another() {
        let mut vm = test_vm(&[
            (
                "Gadget/a.lua",
                "leaked = 1; function shared_name() return 1 end",
            ),
            ("Gadget/b.lua", "seen = leaked; seen_function = shared_name"),
        ]);
        vm.load_chunk(ChunkKey::Gadget("a".into()), "Gadget/a.lua")
            .unwrap();
        let b = vm
            .load_chunk(ChunkKey::Gadget("b".into()), "Gadget/b.lua")
            .unwrap();
        assert_eq!(b.opt::<Value>("seen").unwrap(), None);
        assert_eq!(b.opt::<Value>("seen_function").unwrap(), None);
        let globals = vm.lua().globals();
        assert_eq!(globals.raw_get::<Value>("leaked").unwrap(), Value::Nil);
    }

    #[test]
    fn underscore_g_and_the_environment_metatable_stay_inside_one_group() {
        let mut vm = test_vm(&[
            (
                "Gadget/a.lua",
                "_G.leaked = 1\n\
                 hidden = getmetatable(_ENV) == false\n\
                 locked = not pcall(setmetatable, _ENV, {})",
            ),
            ("Gadget/b.lua", "seen = leaked"),
        ]);
        let a = vm
            .load_chunk(ChunkKey::Gadget("a".into()), "Gadget/a.lua")
            .unwrap();
        let b = vm
            .load_chunk(ChunkKey::Gadget("b".into()), "Gadget/b.lua")
            .unwrap();
        assert_eq!(a.req::<i64>("leaked").unwrap(), 1);
        assert!(a.req::<bool>("hidden").unwrap());
        assert!(a.req::<bool>("locked").unwrap());
        assert_eq!(b.opt::<Value>("seen").unwrap(), None);
    }

    #[test]
    fn require_runs_the_common_module_in_the_callers_environment() {
        let result = probe(
            "triggers = {}\n\
             require \"V3_0/Appender\"\n\
             require \"Helper\"\n\
             result = #triggers == 1 and triggers[1].name == 'APPENDED' and helper() == 7",
        );
        assert_eq!(result, Value::Boolean(true));
    }

    #[test]
    fn require_runs_a_module_once_per_environment() {
        let mut sources = vec![
            (
                "Gadget/a.lua",
                "triggers = {}; require \"V3_0/Appender\"; require \"V3_0/Appender\"",
            ),
            ("Gadget/b.lua", "triggers = {}; require \"V3_0/Appender\""),
        ];
        sources.extend(COMMON);
        let mut vm = test_vm(&sources);
        let a = vm
            .load_chunk(ChunkKey::Gadget("a".into()), "Gadget/a.lua")
            .unwrap();
        let b = vm
            .load_chunk(ChunkKey::Gadget("b".into()), "Gadget/b.lua")
            .unwrap();
        assert_eq!(a.req::<i64>("loads").unwrap(), 1);
        assert_eq!(b.req::<i64>("loads").unwrap(), 1);
    }

    #[test]
    fn a_missing_required_module_fails_with_its_name() {
        let mut vm = test_vm(&[("Gadget/a.lua", "require \"V9_9/NoSuchModule\"")]);
        let error = vm
            .load_chunk(ChunkKey::Gadget("a".into()), "Gadget/a.lua")
            .err()
            .unwrap();
        assert!(matches!(error, LuaError::Runtime { .. }), "{error}");
        assert!(
            error.to_string().contains("Common/V9_9/NoSuchModule.lua"),
            "{error}"
        );
    }
}
