use open_shen_lua::mlua::{self, Lua, MultiValue, Table};
use open_shen_script::{OrZero, Ret, ScriptCx, ScriptError, bind};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetFleurFairMultistagePlayGalleryIdVec",
        no_fleur_fair_play::<Vec<u32>>,
    )?;
    bind(
        lua,
        lib,
        "SetFleurFairMultistagePlayBuffEnergy",
        no_fleur_fair_play::<i64>,
    )?;
    bind(
        lua,
        lib,
        "AddFleurFairMultistagePlayBuffEnergy",
        no_fleur_fair_play::<i64>,
    )?;
    bind(
        lua,
        lib,
        "GetFleurFairMultistagePlayBuffEnergy",
        no_fleur_fair_play::<OrZero>,
    )?;
    bind(
        lua,
        lib,
        "FinishFleurFairGalleryStageByUid",
        no_fleur_fair_play::<i64>,
    )?;
    bind(
        lua,
        lib,
        "GetFleurFairMultistagePlayGalleryTempValue",
        no_fleur_fair_play::<OrZero>,
    )
}

/// Official `findPlay<FleurFairMultistagePlay>`; the kind is not built, so nothing is found.
fn no_fleur_fair_play<R: Ret>(_: &mut ScriptCx, _: MultiValue) -> Result<R, ScriptError> {
    Err(ScriptError::BadArgument {
        name: "play_index",
        message: "no fleur fair play: the kind is not built".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use crate::testing::*;

    #[test]
    fn the_fleur_fair_play_calls_answer_officials_failure() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 })
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 2, 2, {}, { 1 }))
            Record(context, #ScriptLib.GetFleurFairMultistagePlayGalleryIdVec(context, 9, 1))
            Record(context, ScriptLib.SetFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1, 50))
            Record(context, ScriptLib.AddFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1, -5))
            Record(context, ScriptLib.GetFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1))
            Record(context, ScriptLib.FinishFleurFairGalleryStageByUid(context, 9, 1, 1, true))
            Record(context, ScriptLib.GetFleurFairMultistagePlayGalleryTempValue(context, 9, 1, "score"))
            "#,
        );
        harness.make_dungeon();

        let expected = ["-1", "0", "-1", "-1", "0", "-1", "0"];
        assert_eq!(harness.call(), expected);
    }
}
