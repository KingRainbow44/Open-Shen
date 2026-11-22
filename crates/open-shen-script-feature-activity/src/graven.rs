use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_script::{Ret, ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "InvaildGravenPhotoBundleMark",
        invaild_photo_bundle_mark,
    )
}

/// Official returns nothing; a call that fails returns nothing too.
struct Nil;

impl Ret for Nil {
    fn failure() -> Self {
        Self
    }
}

impl IntoLua for Nil {
    fn into_lua(self, _: &Lua) -> mlua::Result<Value> {
        Ok(Value::Nil)
    }
}

/// Official's path with no Graven Innocence activity opening; that kind is not built here.
fn invaild_photo_bundle_mark(_: &mut ScriptCx, _group_bundle_id: u32) -> Result<Nil, ScriptError> {
    Ok(Nil)
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    #[test]
    fn invaild_graven_photo_bundle_mark_answers_nil() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.InvaildGravenPhotoBundleMark(context, 20150132) == nil)",
        );

        assert_eq!(harness.call(), ["true"]);
    }
}
