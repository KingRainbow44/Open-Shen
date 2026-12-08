pub(super) mod fleur_fair;
pub(super) mod hide_and_seek;
pub(super) mod tower_defense;

use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_script::{OrZero, Ret, ScriptCx, ScriptError, bind};
use open_shen_types::{GroupId, Uid};
use open_shen_world_play::PlayError;
use open_shen_world_play::multistage::{self, char_amusement};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "InitSceneMultistagePlay", init_play)?;
    bind(lua, lib, "StartSceneMultiStagePlayStage", start_stage)?;
    bind(lua, lib, "EndSceneMultiStagePlayStage", end_stage)?;
    bind(lua, lib, "EndSceneMultiStagePlay", end_play)?;
    bind(lua, lib, "SetSceneMultiStagePlayValue", set_value)?;
    bind(lua, lib, "SetSceneMultiStagePlayValues", set_values)?;
    bind(lua, lib, "SetSceneMultiStagePlayUidValue", set_uid_value)?;
    bind(lua, lib, "GetSceneMultiStagePlayUidValue", get_uid_value)?;
    bind(lua, lib, "AddSceneMultiStagePlayUidValue", add_uid_value)?;
    bind(
        lua,
        lib,
        "CharAmusementMultistagePlaySwitchTeam",
        switch_team,
    )?;
    bind(lua, lib, "CharAmusementUpdateScore", update_score)?;
    bind(lua, lib, "GetCharAmusementGalleryTarget", gallery_target)?;
    bind(
        lua,
        lib,
        "GetCharAmusementMultistagePlayGalleryIdVec",
        gallery_ids,
    )
}

/// `CharAmusementUpdateScore` returns nothing to the script.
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

pub(crate) fn refused(error: PlayError) -> ScriptError {
    ScriptError::BadArgument { name: "play_index", message: error.to_string() }
}

pub(crate) fn no_play(group_id: GroupId, play_index: u32) -> ScriptError {
    ScriptError::BadArgument {
        name: "play_index",
        message: format!("group {group_id} runs no multistage play {play_index}"),
    }
}

/// The frame's group, then its play by index.
fn frame_play(cx: &ScriptCx, play_index: u32) -> Result<Entity, ScriptError> {
    cx.group()?;
    let group_id = cx.frame.group_id;

    multistage::find(cx.world, cx.frame.scene, group_id, play_index)
        .ok_or_else(|| no_play(group_id, play_index))
}

/// Loads the registered group, then finds its play by index.
fn group_play(cx: &mut ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    cx.load_group_in_scene(group_id)?;

    multistage::find(cx.world, cx.frame.scene, group_id, play_index)
        .ok_or_else(|| no_play(group_id, play_index))
}

/// The char amusement play at the key alone, with no group lookup.
fn amusement_play(cx: &ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let play = multistage::find(cx.world, cx.frame.scene, group_id, play_index);

    play.filter(|play| {
        cx.world
            .get::<char_amusement::CharAmusementPlay>(*play)
            .is_some()
    })
    .ok_or_else(|| no_play(group_id, play_index))
}

/// The string keys with whole number values, and whether every entry was one.
fn whole_numbers(table: &Table) -> (BTreeMap<String, u32>, bool) {
    let mut numbers = BTreeMap::new();
    let mut all = true;
    for (key, value) in table.pairs::<Value, Value>().flatten() {
        let number = match value {
            Value::Integer(number) => u32::try_from(number).ok(),
            Value::Number(number)
                if number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number) =>
            {
                Some(number as u32)
            }
            _ => None,
        };

        match (key, number) {
            (Value::String(key), Some(number)) => {
                numbers.insert(key.to_string_lossy(), number);
            }
            _ => all = false,
        }
    }

    (numbers, all)
}

/// The string keys whose values are lists of whole numbers, skipping other entries of a list.
fn number_lists(table: &Table) -> BTreeMap<String, Vec<u32>> {
    let mut lists = BTreeMap::new();
    for (key, value) in table.pairs::<Value, Value>().flatten() {
        let (Value::String(key), Value::Table(list)) = (key, value) else {
            continue;
        };

        let entries = list.pairs::<Value, u32>().flatten();
        let numbers = entries.map(|(_, number)| number).collect();
        lists.insert(key.to_string_lossy(), numbers);
    }

    lists
}

/// Mechanicus and chess read the param table, but char amusement does not.
fn init_play(
    cx: &mut ScriptCx,
    (play_index, play_type, params, uids): (u32, u32, Value, Vec<u32>),
) -> Result<i64, ScriptError> {
    cx.group()?;
    let players = uids.into_iter().map(Uid).collect();
    let (params, lists) = match params {
        Value::Table(table) => (whole_numbers(&table).0, number_lists(&table)),
        _ => (BTreeMap::new(), BTreeMap::new()),
    };

    let (scene, group_id) = (cx.frame.scene, cx.frame.group_id);
    multistage::init_with_lists(
        cx.world, scene, group_id, play_index, play_type, players, &params, &lists,
    )
    .map_err(refused)?;

    Ok(0)
}

fn start_stage(
    cx: &mut ScriptCx,
    (play_index, duration, stage_type, name, params): (u32, u32, u32, String, Option<Table>),
) -> Result<i64, ScriptError> {
    let play = frame_play(cx, play_index)?;
    let params = params
        .map(|table| whole_numbers(&table).0)
        .unwrap_or_default();
    multistage::start_stage(cx.world, play, duration, stage_type, &name, &params)
        .map_err(refused)?;

    Ok(0)
}

/// `stage_name` is ignored, and a stage already ended answers 0.
fn end_stage(
    cx: &mut ScriptCx,
    (play_index, _name, success): (u32, Value, bool),
) -> Result<i64, ScriptError> {
    let play = frame_play(cx, play_index)?;
    multistage::end_stage(cx.world, play, success);

    Ok(0)
}

fn end_play(cx: &mut ScriptCx, (play_index, success): (u32, bool)) -> Result<i64, ScriptError> {
    let play = frame_play(cx, play_index)?;
    multistage::end(cx.world, play, success);

    Ok(0)
}

fn set_value(
    cx: &mut ScriptCx,
    (play_index, name, value, _notify): (u32, String, u32, Option<bool>),
) -> Result<i64, ScriptError> {
    let play = frame_play(cx, play_index)?;
    multistage::set_value(cx.world, play, &name, value).map_err(refused)?;

    Ok(0)
}

fn set_values(
    cx: &mut ScriptCx,
    (play_index, table, _notify): (u32, Table, Option<bool>),
) -> Result<i64, ScriptError> {
    let play = frame_play(cx, play_index)?;
    let (values, all) = whole_numbers(&table);
    if !all {
        return Err(ScriptError::BadArgument {
            name: "param_table",
            message: "not a map of names to whole numbers".to_owned(),
        });
    }

    multistage::set_values(cx.world, play, &values).map_err(refused)?;

    Ok(0)
}

fn set_uid_value(
    cx: &mut ScriptCx,
    (group_id, play_index, name, uid, value): (u32, u32, String, u32, i32),
) -> Result<i64, ScriptError> {
    let play = group_play(cx, group_id, play_index)?;
    multistage::set_uid_value(cx.world, play, Uid(uid), &name, value);

    Ok(0)
}

fn get_uid_value(
    cx: &mut ScriptCx,
    (group_id, play_index, name, uid): (u32, u32, String, u32),
) -> Result<OrZero, ScriptError> {
    let play = group_play(cx, group_id, play_index)?;
    let value = multistage::uid_value(cx.world, play, Uid(uid), &name);

    Ok(OrZero(value.into()))
}

fn add_uid_value(
    cx: &mut ScriptCx,
    (group_id, play_index, name, uid, delta): (u32, u32, String, u32, i32),
) -> Result<i64, ScriptError> {
    let play = group_play(cx, group_id, play_index)?;
    multistage::add_uid_value(cx.world, play, Uid(uid), &name, delta).map_err(refused)?;

    Ok(0)
}

fn switch_team(
    cx: &mut ScriptCx,
    (group_id, play_index, preview_index): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let play = amusement_play(cx, group_id, play_index)?;
    char_amusement::switch_team(cx.world, play, preview_index).map_err(refused)?;

    Ok(0)
}

fn update_score(
    cx: &mut ScriptCx,
    (group_id, play_index, score): (u32, u32, u32),
) -> Result<Nil, ScriptError> {
    let play = amusement_play(cx, group_id, play_index)?;
    char_amusement::add_score(cx.world, play, score);

    Ok(Nil)
}

fn gallery_target(
    cx: &mut ScriptCx,
    (gallery_id, is_mp): (u32, bool),
) -> Result<OrZero, ScriptError> {
    let data = cx.world.resource::<GameData>().0.clone();
    let level = data.activity().char_amusement.level_of_gallery(gallery_id);
    let level = level.ok_or_else(|| ScriptError::BadArgument {
        name: "gallery_id",
        message: format!("no char amusement level plays gallery {gallery_id}"),
    })?;

    let target = if is_mp {
        level.mp_target
    } else {
        level.single_target
    };

    Ok(OrZero(target.into()))
}

fn gallery_ids(
    cx: &mut ScriptCx,
    (group_id, play_index): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let play = amusement_play(cx, group_id, play_index)?;
    Ok(char_amusement::gallery_ids(cx.world, play).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use open_shen_world_play::multistage::char_amusement::CharAmusementPlay;

    use super::*;
    use crate::testing::*;

    fn amusement_play_of(harness: &Harness) -> &CharAmusementPlay {
        let scene = harness.scene();
        let play = multistage::find(&harness.world, scene, CONTROL_GROUP, 1).unwrap();

        harness.world.get::<CharAmusementPlay>(play).unwrap()
    }

    #[test]
    fn init_scene_multistage_play_needs_uids_a_free_key_and_a_built_type() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, {}))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 5, {}, { 1 }))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 }))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 }))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 2, 7, {}, { "x" }))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "-1", "0", "-1", "-1"]);
    }

    #[test]
    fn stage_calls_reach_the_frames_play_and_its_group_events() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.StartSceneMultiStagePlayStage(context, 1, 0, 3, "IdleStage_1", {}))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, ScriptLib.StartSceneMultiStagePlayStage(context, 1, 0, 3, "IdleStage_1", {}))
            Record(context, ScriptLib.EndSceneMultiStagePlayStage(context, 1, "IdleStage_1", true))
            Record(context, ScriptLib.EndSceneMultiStagePlayStage(context, 1, "IdleStage_1", false))
            Record(context, ScriptLib.EndSceneMultiStagePlay(context, 1, true))
            Record(context, ScriptLib.EndSceneMultiStagePlay(context, 1, true))
            "#,
        );

        let expected = [
            "-1",
            "0",
            "0",
            "0",
            "0",
            "-1",
            "stage 78 1 3 0 IdleStage_1",
            "stage 63 1 3 1 IdleStage_1",
        ];
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn a_preview_stage_needs_its_index_in_the_table() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, ScriptLib.StartSceneMultiStagePlayStage(context, 1, 40, 12, "WaitStage_1", {}))
            local params = { preview_stage_index = 2, preview_display_duration = 40 }
            Record(context, ScriptLib.StartSceneMultiStagePlayStage(context, 1, 40, 12, "WaitStage_2", params))
            "#,
        );
        harness.put_amusement_context();

        let lines = harness.call();

        assert_eq!(lines[..2], ["-1", "0"]);
        assert_eq!(amusement_play_of(&harness).preview_index, 2);
    }

    #[test]
    fn play_values_are_refused_without_a_kind_setter() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.SetSceneMultiStagePlayValues(context, 1, {}, false))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, ScriptLib.SetSceneMultiStagePlayValue(context, 1, "round", 1, false))
            Record(context, ScriptLib.SetSceneMultiStagePlayValues(context, 1, { round = 1 }, false))
            Record(context, ScriptLib.SetSceneMultiStagePlayValues(context, 1, {}, false))
            Record(context, ScriptLib.SetSceneMultiStagePlayValues(context, 1, { round = "x" }, false))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "-1", "-1", "0", "-1"]);
    }

    #[test]
    fn uid_values_are_set_read_and_added_by_group_id() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.GetSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1))
            Record(context, ScriptLib.SetSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1, 3))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, ScriptLib.AddSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1, 2))
            Record(context, ScriptLib.SetSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1, 3))
            Record(context, ScriptLib.AddSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1, -5))
            Record(context, ScriptLib.GetSceneMultiStagePlayUidValue(context, 9, 1, "coins", 1))
            Record(context, ScriptLib.GetSceneMultiStagePlayUidValue(context, 8, 1, "coins", 1))
            "#,
        );

        assert_eq!(harness.call(), ["0", "-1", "-1", "0", "0", "-2", "0"]);
    }

    #[test]
    fn char_amusement_gallery_ids_follow_the_context_levels() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            local ids = ScriptLib.GetCharAmusementMultistagePlayGalleryIdVec(context, 9, 1)
            Record(context, table.concat(ids, ","))
            Record(context, #ScriptLib.GetCharAmusementMultistagePlayGalleryIdVec(context, 9, 2))
            "#,
        );
        harness.put_amusement_context();

        assert_eq!(harness.call(), ["28009,28011,28013", "0"]);
    }

    #[test]
    fn get_char_amusement_gallery_target_reads_the_level_of_the_gallery() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.GetCharAmusementGalleryTarget(context, 28009, true))
            Record(context, ScriptLib.GetCharAmusementGalleryTarget(context, 28009, false))
            Record(context, ScriptLib.GetCharAmusementGalleryTarget(context, 1001, true))
            "#,
        );

        assert_eq!(harness.call(), ["75", "35", "0"]);
    }

    #[test]
    fn char_amusement_update_score_answers_nil_and_adds_to_the_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, tostring(ScriptLib.CharAmusementUpdateScore(context, 9, 1, 4)))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            Record(context, tostring(ScriptLib.CharAmusementUpdateScore(context, 9, 1, 4)))
            ScriptLib.CharAmusementUpdateScore(context, 9, 1, 3)
            "#,
        );

        assert_eq!(harness.call(), ["nil", "nil"]);
        assert_eq!(amusement_play_of(&harness).score, 7);
    }

    #[test]
    fn char_amusement_switch_team_needs_its_preview_stage_and_index() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.CharAmusementMultistagePlaySwitchTeam(context, 9, 1, 2))
            ScriptLib.InitSceneMultistagePlay(context, 1, 7, {}, { 1 })
            ScriptLib.StartSceneMultiStagePlayStage(context, 1, 40, 12, "WaitStage_1", { preview_stage_index = 1 })
            Record(context, ScriptLib.CharAmusementMultistagePlaySwitchTeam(context, 9, 1, 1))
            ScriptLib.StartSceneMultiStagePlayStage(context, 1, 40, 12, "WaitStage_2", { preview_stage_index = 2 })
            Record(context, ScriptLib.CharAmusementMultistagePlaySwitchTeam(context, 9, 1, 3))
            Record(context, ScriptLib.CharAmusementMultistagePlaySwitchTeam(context, 9, 1, 2))
            "#,
        );
        harness.put_amusement_context();

        assert_eq!(harness.call()[..4], ["-1", "-1", "-1", "0"]);
    }
}
