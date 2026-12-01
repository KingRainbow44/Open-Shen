use open_shen_ecs::prelude::*;
use open_shen_feature_activity::graven_innocence::invalid_photo_bundle;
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

/// Official `Scene::getOwnPlayer`, then its opening Graven Innocence, which marks the bundle.
fn invaild_photo_bundle_mark(cx: &mut ScriptCx, group_bundle_id: u32) -> Result<Nil, ScriptError> {
    let uid = cx.frame.owner_uid;
    if let Some(owner) = cx.world.resource::<PlayerIndex>().get(uid) {
        invalid_photo_bundle(cx.world, owner, group_bundle_id);
    }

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
