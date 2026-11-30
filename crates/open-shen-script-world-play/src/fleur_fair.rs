use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{GroupId, Uid};
use open_shen_world_play::multistage;
use open_shen_world_play::multistage::fleur_fair::{self, FleurFairPlay};

use crate::multistage::{no_play, refused};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "GetFleurFairMultistagePlayGalleryIdVec",
        gallery_ids,
    )?;
    bind(lua, lib, "SetFleurFairMultistagePlayBuffEnergy", set_energy)?;
    bind(lua, lib, "AddFleurFairMultistagePlayBuffEnergy", add_energy)?;
    bind(lua, lib, "GetFleurFairMultistagePlayBuffEnergy", get_energy)?;
    bind(
        lua,
        lib,
        "FinishFleurFairGalleryStageByUid",
        finish_gallery_stage,
    )?;
    bind(
        lua,
        lib,
        "GetFleurFairMultistagePlayGalleryTempValue",
        gallery_temp_value,
    )
}

/// Official `findPlay<FleurFairMultistagePlay>` keyed `(group_id, play_index)`.
fn fleur_fair_play(cx: &ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let play = multistage::find(cx.world, cx.frame.scene, group_id, play_index);
    play.filter(|play| cx.world.get::<FleurFairPlay>(*play).is_some())
        .ok_or_else(|| no_play(group_id, play_index))
}

fn gallery_ids(
    cx: &mut ScriptCx,
    (group_id, play_index): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    Ok(fleur_fair::gallery_ids(cx.world, play))
}

fn set_energy(
    cx: &mut ScriptCx,
    (group_id, play_index, uid, energy): (u32, u32, u32, u32),
) -> Result<i64, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    fleur_fair::set_energy(cx.world, play, Uid(uid), energy);
    Ok(0)
}

fn add_energy(
    cx: &mut ScriptCx,
    (group_id, play_index, uid, delta): (u32, u32, u32, i32),
) -> Result<i64, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    fleur_fair::add_energy(cx.world, play, Uid(uid), delta);
    Ok(0)
}

fn get_energy(
    cx: &mut ScriptCx,
    (group_id, play_index, uid): (u32, u32, u32),
) -> Result<OrZero, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    let energy = fleur_fair::energy(cx.world, play, Uid(uid));
    Ok(OrZero(energy.into()))
}

/// `is_last_player` only picks official's notify, which has no command to send.
fn finish_gallery_stage(
    cx: &mut ScriptCx,
    (group_id, play_index, uid, _is_last_player): (u32, u32, u32, bool),
) -> Result<i64, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    fleur_fair::finish_gallery_stage(cx.world, play, Uid(uid)).map_err(refused)?;
    Ok(0)
}

fn gallery_temp_value(
    cx: &mut ScriptCx,
    (group_id, play_index, key): (u32, u32, String),
) -> Result<OrZero, ScriptError> {
    let play = fleur_fair_play(cx, group_id, play_index)?;
    let value = fleur_fair::gallery_temp_value(cx.world, play, &key);
    Ok(OrZero(value.into()))
}

#[cfg(test)]
mod tests {
    use crate::testing::*;

    #[test]
    fn the_fleur_fair_play_calls_answer_officials_failure_without_the_play() {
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

    #[test]
    fn the_fleur_fair_calls_read_and_change_the_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 2, {}, { 1 }))
            Record(context, table.concat(ScriptLib.GetFleurFairMultistagePlayGalleryIdVec(context, 9, 1), ","))
            Record(context, ScriptLib.SetFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1, 50))
            Record(context, ScriptLib.AddFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1, -20))
            Record(context, ScriptLib.GetFleurFairMultistagePlayBuffEnergy(context, 9, 1, 1))
            Record(context, ScriptLib.FinishFleurFairGalleryStageByUid(context, 9, 1, 1, true))
            Record(context, ScriptLib.GetFleurFairMultistagePlayGalleryTempValue(context, 9, 1, "score"))
            "#,
        );
        harness.make_fleur_fair_dungeon();

        let expected = ["0", "6006,6003", "0", "0", "30", "-1", "0"];
        assert_eq!(harness.call(), expected);
    }
}
