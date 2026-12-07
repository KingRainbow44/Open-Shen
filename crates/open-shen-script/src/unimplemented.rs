use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use tracing::warn;

use crate::catalogue::{self, Fallback};

static STUBBED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// An empty `ScriptLib` whose `__index` stubs any name nobody bound, so install order is free.
pub(crate) fn new_script_lib(lua: &Lua) -> mlua::Result<Table> {
    let lib = lua.create_table()?;
    let meta = lua.create_table()?;
    let index = lua.create_function(|lua, (lib, key): (Table, Value)| stub(lua, &lib, key))?;
    meta.raw_set("__index", index)?;
    lib.set_metatable(Some(meta))?;

    Ok(lib)
}

/// A name outside the catalogue is a post-7.1 function: it returns 0 like a status function.
fn stub(lua: &Lua, lib: &Table, key: Value) -> mlua::Result<Value> {
    let Value::String(name) = key else {
        return Ok(Value::Nil);
    };

    let name = name.to_string_lossy();
    let (fallback, provider) = match catalogue::entry(&name) {
        Some(entry) => (entry.fallback, entry.provider),
        None => (Fallback::Zero, "not in the catalogue"),
    };

    let stub = lua.create_function(move |lua, _: MultiValue| fallback.value(lua))?;
    lib.raw_set(name.as_str(), stub.clone())?;
    if first_stub(&name) {
        let value = fallback.label();
        warn!("ScriptLib.{name} is not bound ({provider}); returning {value}");
    }

    Ok(Value::Function(stub))
}

/// True the first time this process stubs `name`.
pub(crate) fn first_stub(name: &str) -> bool {
    STUBBED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(name.to_owned())
}

impl Fallback {
    /// A fresh table on every call: scripts write into what they get back.
    fn value(self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Zero => Value::Integer(0),
            Self::MinusOne => Value::Integer(-1),
            Self::False => Value::Boolean(false),
            Self::EmptyTable => Value::Table(lua.create_table()?),
            Self::EmptyString => Value::String(lua.create_string("")?),
            Self::ZeroVector => {
                let vector = lua.create_table()?;
                for axis in ["x", "y", "z"] {
                    vector.raw_set(axis, 0)?;
                }

                Value::Table(vector)
            }
            Self::Nil => Value::Nil,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Zero => "0",
            Self::MinusOne => "-1",
            Self::False => "false",
            Self::EmptyTable => "{}",
            Self::EmptyString => "\"\"",
            Self::ZeroVector => "{x = 0, y = 0, z = 0}",
            Self::Nil => "nil",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::bare_vm;

    fn eval<T: mlua::FromLua>(source: &str) -> T {
        bare_vm().lua().load(source).eval().unwrap()
    }

    #[test]
    fn an_unbound_catalogue_function_returns_its_fallback() {
        assert_eq!(eval::<i64>("return ScriptLib.GetGroupMonsterCount({})"), -1);
        assert_eq!(eval::<i64>("return ScriptLib.CreateMonster({}, {})"), 0);
        assert!(!eval::<bool>(
            "return ScriptLib.IsPlayerAllAvatarDie({}, 1)"
        ));
        assert_eq!(
            eval::<i64>("return #ScriptLib.GetGatherConfigIdList({})"),
            0
        );
        assert_eq!(
            eval::<String>("return ScriptLib.GetLevelTagNameById({}, 1)"),
            ""
        );
        let lua = Lua::new();
        let Value::Table(pos) = Fallback::ZeroVector.value(&lua).unwrap() else {
            panic!("a zero vector is a table");
        };

        let axes: Vec<f64> = ["x", "y", "z"].map(|axis| pos.get(axis).unwrap()).into();
        assert_eq!(axes, [0.0, 0.0, 0.0]);
        assert!(eval::<bool>(
            "return ScriptLib.TreasureSeelieCollectOrbsNotify({}, 1, 2, 3) == nil"
        ));
    }

    #[test]
    fn an_unknown_scriptlib_name_returns_zero() {
        assert_eq!(
            eval::<i64>("return ScriptLib.SomeFunctionFromAFutureClient({})"),
            0
        );
    }

    #[test]
    fn a_stub_is_stored_once_it_is_made() {
        let vm = bare_vm();
        let stored: bool = vm
            .lua()
            .load(
                "local first = ScriptLib.GetGroupMonsterCount\n\
                 return rawget(ScriptLib, 'GetGroupMonsterCount') == first",
            )
            .eval()
            .unwrap();
        assert!(stored);
    }

    #[test]
    fn a_stub_logs_once_per_name() {
        assert!(first_stub("a_stub_logs_once_per_name"));
        assert!(!first_stub("a_stub_logs_once_per_name"));
    }

    #[test]
    fn a_table_fallback_is_fresh_on_every_call() {
        let fresh: bool = eval(
            "local a = ScriptLib.GetGatherConfigIdList({})\n\
             a[1] = 5\n\
             return #ScriptLib.GetGatherConfigIdList({}) == 0",
        );
        assert!(fresh);
    }
}
