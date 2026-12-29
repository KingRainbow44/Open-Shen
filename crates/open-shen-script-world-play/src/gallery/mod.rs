pub(super) mod ability;
pub(super) mod kinds;

use std::collections::BTreeSet;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId, Retcode, Uid};
use open_shen_world_play::gallery::{self, GalleryId, StopReason};
use open_shen_world_play::{Gallery, PlayError, ScoreType, ScoreUpdate};

/// Most uids `SetPlayerStartGallery` takes.
const MAX_START_UIDS: usize = 4;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "StartGallery", start_gallery)?;
    bind(lua, lib, "SetPlayerStartGallery", set_player_start_gallery)?;
    bind(lua, lib, "StopGallery", stop_gallery)?;
    bind(lua, lib, "StopGalleryByReason", stop_gallery_by_reason)?;
    bind(lua, lib, "IsGalleryStart", is_gallery_start)?;
    bind(lua, lib, "InitGalleryProgressScore", init_progress_score)?;
    bind(
        lua,
        lib,
        "InitGalleryProgressWithScore",
        init_progress_with_score,
    )?;
    bind(lua, lib, "AddGalleryProgressScore", add_progress_score)?;
    bind(lua, lib, "SetGalleryProgressScore", set_progress_score)?;
    bind(lua, lib, "GetGalleryProgressScore", get_progress_score)?;
    bind(lua, lib, "SetGalleryRevivePoint", set_revive_point)?;
    bind(lua, lib, "UpdatePlayerGalleryScore", update_player_score)?;
    bind(lua, lib, "GetGalleryUidList", get_uid_list)?;
    bind(lua, lib, "GetGalleryTransaction", get_transaction)
}

fn start_gallery(cx: &mut ScriptCx, gallery_id: u32) -> Result<i64, ScriptError> {
    let started = gallery::start(cx.world, cx.frame.scene, GalleryId(gallery_id));

    name_starter(cx, started)
}

/// A row without a control group has the script's own group for one.
fn name_starter(cx: &mut ScriptCx, started: Result<Entity, PlayError>) -> Result<i64, ScriptError> {
    let gallery = started.map_err(|error| ScriptError::BadArgument {
        name: "gallery_id",
        message: error.to_string(),
    })?;

    if let Some(mut held) = cx.world.get_mut::<Gallery>(gallery) {
        held.starter = Some(cx.frame.group_id);
    }

    Ok(0)
}

/// Starts the gallery for at most `MAX_START_UIDS` uids, and `start_for` refuses a home scene.
fn set_player_start_gallery(
    cx: &mut ScriptCx,
    (gallery_id, uids): (u32, Vec<u32>),
) -> Result<i64, ScriptError> {
    let uids: BTreeSet<u32> = uids.into_iter().collect();
    if uids.len() > MAX_START_UIDS {
        return Err(ScriptError::BadArgument {
            name: "uid_list",
            message: format!("{} uids, at most {MAX_START_UIDS}", uids.len()),
        });
    }

    let players = uids.into_iter().map(Uid).collect();
    let id = GalleryId(gallery_id);
    let started = gallery::start_for(cx.world, cx.frame.scene, id, players);

    name_starter(cx, started)
}

fn stop_gallery(cx: &mut ScriptCx, (gallery_id, is_fail): (u32, bool)) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let reason = if is_fail {
        StopReason::LuaFail
    } else {
        StopReason::LuaSuccess
    };

    gallery::stop(cx.world, gallery, reason, is_fail);

    Ok(0)
}

fn stop_gallery_by_reason(
    cx: &mut ScriptCx,
    (gallery_id, code): (u32, u32),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let reason = StopReason::from_code(code).ok_or_else(|| ScriptError::BadArgument {
        name: "reason",
        message: format!("{code} is no `GalleryStopReason`"),
    })?;
    gallery::stop(cx.world, gallery, reason, reason != StopReason::LuaSuccess);

    Ok(0)
}

/// A gallery still preparing counts as started.
fn is_gallery_start(cx: &mut ScriptCx, gallery_id: u32) -> Result<bool, ScriptError> {
    Ok(held(cx, gallery_id)?.stage.is_running())
}

fn init_progress_score(
    cx: &mut ScriptCx,
    (key, gallery_id, stages, ui_form, score_type): (String, u32, Table, u32, u32),
) -> Result<i64, ScriptError> {
    init_progress(cx, &key, gallery_id, &stages, 0, ui_form, score_type)
}

fn init_progress_with_score(
    cx: &mut ScriptCx,
    (key, gallery_id, stages, init, ui_form, score_type): (String, u32, Table, u32, u32, u32),
) -> Result<i64, ScriptError> {
    init_progress(cx, &key, gallery_id, &stages, init, ui_form, score_type)
}

fn init_progress(
    cx: &mut ScriptCx,
    key: &str,
    gallery_id: u32,
    stages: &Table,
    init: u32,
    ui_form: u32,
    score_type: u32,
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let stages = stages
        .sequence_values::<u32>()
        .collect::<mlua::Result<Vec<_>>>()
        .map_err(|error| ScriptError::BadArgument {
            name: "progress_table",
            message: error.to_string(),
        })?;

    let score_type = ScoreType::from_code(score_type);
    gallery::init_progress(cx.world, gallery, key, stages, init, ui_form, score_type)
        .map_err(refused)?;

    Ok(0)
}

fn add_progress_score(
    cx: &mut ScriptCx,
    (key, gallery_id, delta): (String, u32, i32),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    gallery::add_progress_score(cx.world, gallery, &key, delta.into()).map_err(refused)?;

    Ok(0)
}

fn set_progress_score(
    cx: &mut ScriptCx,
    (key, gallery_id, score): (String, u32, u32),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    gallery::set_progress_score(cx.world, gallery, &key, score).map_err(refused)?;

    Ok(0)
}

/// A missing gallery or key answers 0.
fn get_progress_score(
    cx: &mut ScriptCx,
    (key, gallery_id): (String, u32),
) -> Result<OrZero, ScriptError> {
    let held = held(cx, gallery_id)?;
    let value = held.progress.get(&key).map_or(0, |progress| progress.value);

    Ok(OrZero(value.into()))
}

fn set_revive_point(
    cx: &mut ScriptCx,
    (gallery_id, group_id, config_id): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let (group, config) = (GroupId(group_id), ConfigId(config_id));
    gallery::set_revive_point(cx.world, gallery, group, config).map_err(refused)?;

    Ok(0)
}

fn update_player_score(
    cx: &mut ScriptCx,
    (gallery_id, params): (u32, Table),
) -> Result<i64, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    let mut update = ScoreUpdate {
        uid: cx.frame.uid,
        source_entity: cx.frame.source_entity,
        ..ScoreUpdate::default()
    };

    read_score_table(&mut update, &params);
    gallery::update_player_score(cx.world, gallery, &update).map_err(refused)?;

    Ok(0)
}

/// Only string keys reach the kind, with number, boolean, string or number list values.
fn read_score_table(update: &mut ScoreUpdate, params: &Table) {
    for pair in params.pairs::<Value, Value>() {
        let Ok((Value::String(key), value)) = pair else {
            continue;
        };

        let key = key.to_string_lossy();
        match value {
            Value::Integer(value) => {
                update.numbers.insert(key.clone(), value);
                update.floats.insert(key, value as f64);
            }
            Value::Number(value) => {
                if value.fract() == 0.0 {
                    update.numbers.insert(key.clone(), value as i64);
                }
                update.floats.insert(key, value);
            }
            Value::Boolean(flag) => {
                update.flags.insert(key, flag);
            }
            Value::String(text) => {
                update.texts.insert(key, text.to_string_lossy());
            }
            Value::Table(list) => {
                if let Some(list) = whole_numbers(&list) {
                    update.lists.insert(key, list);
                }
            }
            _ => {}
        }
    }
}

/// `None` once an entry is not a whole number.
fn whole_numbers(list: &Table) -> Option<Vec<i64>> {
    let mut numbers = Vec::new();
    for value in list.sequence_values::<Value>() {
        let number = match value.ok()? {
            Value::Integer(number) => number,
            Value::Number(number) if number.fract() == 0.0 => number as i64,
            _ => return None,
        };
        numbers.push(number);
    }

    Some(numbers)
}

fn get_uid_list(cx: &mut ScriptCx, gallery_id: u32) -> Result<Vec<u32>, ScriptError> {
    let players = &held(cx, gallery_id)?.players;
    Ok(players.iter().map(|uid| uid.0).collect())
}

fn get_transaction(cx: &mut ScriptCx, gallery_id: u32) -> Result<String, ScriptError> {
    Ok(held(cx, gallery_id)?.transaction.clone())
}

/// The gallery with `gallery_id` in the context's scene.
pub(crate) fn find(cx: &ScriptCx, gallery_id: u32) -> Result<Entity, ScriptError> {
    gallery::find(cx.world, cx.frame.scene, GalleryId(gallery_id)).ok_or_else(|| {
        ScriptError::BadArgument {
            name: "gallery_id",
            message: format!("no gallery {gallery_id} in this scene"),
        }
    })
}

fn held<'a>(cx: &'a ScriptCx, gallery_id: u32) -> Result<&'a Gallery, ScriptError> {
    let gallery = find(cx, gallery_id)?;
    cx.world
        .get::<Gallery>(gallery)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "gallery_id",
            message: format!("gallery {gallery_id} is gone"),
        })
}

pub(crate) fn refused(code: Retcode) -> ScriptError {
    ScriptError::BadArgument {
        name: "gallery_id",
        message: format!("refused: {code:?}"),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_types::{ConfigId, GroupId};
    use open_shen_world_play::gallery::kinds::char_amusement::CharAmusementScore;
    use open_shen_world_play::gallery::kinds::luminance::LuminanceStone;
    use open_shen_world_play::gallery::{self, GalleryId, control_groups};
    use open_shen_world_play::{Gallery, ScoreType};

    use crate::testing::{CONTROL_GROUP, FOOTBALL, GENERAL, Harness, LUMINANCE};

    fn running(harness: &Harness, id: u32) -> Option<Gallery> {
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(id))?;
        harness.world.get::<Gallery>(gallery).cloned()
    }

    #[test]
    fn start_gallery_starts_a_row_of_the_frames_scene_once() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StartGallery(context, 1001))
             Record(context, ScriptLib.StartGallery(context, 1001))
             Record(context, ScriptLib.StartGallery(context, 1003))
             Record(context, ScriptLib.StartGallery(context, 4242))
             Record(context, ScriptLib.IsGalleryStart(context, 1001))",
        );

        assert_eq!(harness.call(), ["0", "-1", "-1", "-1", "true"]);
        assert!(running(&harness, GENERAL).is_some());
    }

    #[test]
    fn a_gallery_without_a_control_group_answers_to_the_group_that_started_it() {
        for start in [
            "ScriptLib.StartGallery(context, 1002)",
            "ScriptLib.SetPlayerStartGallery(context, 1002, {1})",
        ] {
            let mut harness = Harness::new(start);
            harness.call();

            let heard = |src| control_groups(&harness.world, harness.scene(), src);
            assert_eq!(heard(None), [CONTROL_GROUP].into(), "{start}");
            assert_eq!(heard(Some(CONTROL_GROUP)), [CONTROL_GROUP].into());
            assert!(heard(Some(GroupId(8))).is_empty());
        }
    }

    #[test]
    fn a_row_with_a_control_group_hears_a_call_from_any_group() {
        let mut harness = Harness::new("ScriptLib.StartGallery(context, 1001)");
        harness.call();

        let heard = control_groups(&harness.world, harness.scene(), Some(GroupId(8)));

        assert_eq!(heard, [CONTROL_GROUP].into());
    }

    #[test]
    fn set_player_start_gallery_starts_for_the_listed_uids_up_to_four() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetPlayerStartGallery(context, 1001, {1, 2, 3, 4, 5}))
             Record(context, ScriptLib.SetPlayerStartGallery(context, 1001, {4, 1, 4, 2}))
             Record(context, ScriptLib.SetPlayerStartGallery(context, 1001, {1}))
             Record(context, ScriptLib.SetPlayerStartGallery(context, 1003, {1}))
             Record(context, table.concat(ScriptLib.GetGalleryUidList(context, 1001), ','))",
        );

        assert_eq!(harness.call(), ["-1", "0", "-1", "-1", "1,2,4"]);
        assert_eq!(running(&harness, GENERAL).unwrap().owner.0, 1);
    }

    #[test]
    fn set_player_start_gallery_refuses_a_non_integer_uid() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetPlayerStartGallery(context, 1001, {1, 'x'}))
             Record(context, ScriptLib.SetPlayerStartGallery(context, 1001, {1, -2}))",
        );

        assert_eq!(harness.call(), ["-1", "-1"]);
        assert!(running(&harness, GENERAL).is_none());
    }

    #[test]
    fn stop_gallery_passes_is_fail_as_the_interrupt_flag() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.StopGallery(context, 1001, true))
             Record(context, ScriptLib.IsGalleryStart(context, 1001))
             ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.StopGallery(context, 1001, false))",
        );

        let lua_fail = "stop 1001 1 4";
        let lua_success = "stop 1001 0 3";
        assert_eq!(harness.call(), ["0", "false", "0", lua_fail, lua_success]);
    }

    #[test]
    fn stop_gallery_by_reason_refuses_a_code_past_the_enum() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.StopGalleryByReason(context, 1001, 16))
             Record(context, ScriptLib.StopGalleryByReason(context, 1001, 3))
             ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.StopGalleryByReason(context, 1001, 1))",
        );

        let lua_success = "stop 1001 0 3";
        let time_up = "stop 1001 1 1";
        assert_eq!(harness.call(), ["-1", "0", "0", lua_success, time_up]);
    }

    #[test]
    fn every_gallery_call_on_a_missing_gallery_answers_its_failure() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.StopGallery(context, 1001, false))
             Record(context, ScriptLib.StopGalleryByReason(context, 1001, 3))
             Record(context, ScriptLib.IsGalleryStart(context, 1001))
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'k', 1001, {0, 10}, 1, 0))
             Record(context, ScriptLib.InitGalleryProgressWithScore(context, 'k', 1001, {0, 10}, 2, 1, 0))
             Record(context, ScriptLib.AddGalleryProgressScore(context, 'k', 1001, 1))
             Record(context, ScriptLib.SetGalleryProgressScore(context, 'k', 1001, 1))
             Record(context, ScriptLib.GetGalleryProgressScore(context, 'k', 1001))
             Record(context, ScriptLib.SetGalleryRevivePoint(context, 1001, 9, 901))
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 1001, { uid = 1 }))
             Record(context, #ScriptLib.GetGalleryUidList(context, 1001))
             Record(context, '[' .. ScriptLib.GetGalleryTransaction(context, 1001) .. ']')",
        );

        let failures = [
            "-1", "-1", "false", "-1", "-1", "-1", "-1", "0", "-1", "-1", "0", "[]",
        ];
        assert_eq!(harness.call(), failures);
    }

    #[test]
    fn gallery_progress_inits_adds_sets_and_reads_by_key() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'kills', 1001, {0, 5, 10}, 1, 0))
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'kills', 1001, {0, 5, 10}, 1, 0))
             Record(context, ScriptLib.AddGalleryProgressScore(context, 'kills', 1001, 4))
             Record(context, ScriptLib.GetGalleryProgressScore(context, 'kills', 1001))
             Record(context, ScriptLib.SetGalleryProgressScore(context, 'kills', 1001, 7))
             Record(context, ScriptLib.GetGalleryProgressScore(context, 'kills', 1001))
             Record(context, ScriptLib.InitGalleryProgressWithScore(context, 'coins', 1001, {0, 20}, 3, 0, 1))
             Record(context, ScriptLib.GetGalleryProgressScore(context, 'coins', 1001))
             Record(context, ScriptLib.GetGalleryProgressScore(context, 'none', 1001))
             Record(context, ScriptLib.AddGalleryProgressScore(context, 'none', 1001, 1))",
        );

        let lines = ["0", "-1", "0", "4", "0", "7", "0", "3", "0", "-1"];
        assert_eq!(harness.call(), lines);
        let held = running(&harness, GENERAL).unwrap();
        assert_eq!(held.progress["kills"].score_type, ScoreType::Degrade);
        assert_eq!(held.progress["kills"].ui_form, 1);
        assert_eq!(held.progress["coins"].score_type, ScoreType::NoDegrade);
    }

    #[test]
    fn a_stage_table_with_a_non_integer_entry_is_minus_one() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'k', 1001, {0, 'x'}, 1, 0))
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'k', 1001, {0, -1}, 1, 0))
             Record(context, ScriptLib.InitGalleryProgressScore(context, 'k', 1001, {0, 5}, 1, 0))",
        );

        assert_eq!(harness.call(), ["-1", "-1", "0"]);
    }

    #[test]
    fn gallery_uid_list_and_transaction_read_the_running_gallery() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, table.concat(ScriptLib.GetGalleryUidList(context, 1001), ','))
             Record(context, ScriptLib.GetGalleryTransaction(context, 1001))",
        );

        let lines = harness.call();
        let held = running(&harness, GENERAL).unwrap();
        assert_eq!(lines, ["1".to_owned(), held.transaction]);
    }

    #[test]
    fn set_gallery_revive_point_needs_a_point_of_the_loaded_group() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.SetGalleryRevivePoint(context, 1001, 9, 901))
             Record(context, ScriptLib.SetGalleryRevivePoint(context, 1001, 9, 902))",
        );

        assert_eq!(harness.call(), ["0", "-1"]);
        let held = running(&harness, GENERAL).unwrap();
        assert_eq!(held.revive_point, Some((GroupId(9), ConfigId(901))));
    }

    #[test]
    fn update_player_gallery_score_reaches_the_kind_and_refuses_a_kind_without_scores() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 1001)
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 1001, { uid = 1 }))
             ScriptLib.StopGallery(context, 1001, false)
             ScriptLib.StartGallery(context, 19001)
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 19001, { uid = 1, monster_id = 7, note = 'x' }))
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 19001, { uid = 99, monster_id = 7 }))",
        );

        assert_eq!(harness.call(), ["-1", "0", "-1", "stop 1001 0 3"]);
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(LUMINANCE));
        let stone = harness.world.get::<LuminanceStone>(gallery.unwrap());
        assert_eq!(stone.unwrap().score, 100);
    }

    #[test]
    fn update_player_gallery_score_passes_booleans_to_the_char_amusement_kind() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 28009)
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 28009, { max_score = 35 }))
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 28009, { add_score = 4, is_finish = true, is_success = false }))",
        );

        assert_eq!(harness.call(), ["0", "0"]);
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(FOOTBALL));
        let score = harness.world.get::<CharAmusementScore>(gallery.unwrap());
        let score = *score.unwrap();
        assert_eq!((score.cur_score, score.max_score), (4, 35));
        assert_eq!((score.is_finish, score.is_success), (true, false));
    }

    #[test]
    fn update_player_gallery_score_takes_whole_floats_as_integers() {
        let mut harness = Harness::new(
            "ScriptLib.StartGallery(context, 19001)
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 19001, { uid = 2 / 2, monster_id = 14 / 2 }))
             Record(context, ScriptLib.UpdatePlayerGalleryScore(context, 19001, { uid = 1, monster_id = 7.5 }))",
        );

        assert_eq!(harness.call(), ["0", "0"]);
        let gallery = gallery::find(&harness.world, harness.scene(), GalleryId(LUMINANCE));
        let stone = harness.world.get::<LuminanceStone>(gallery.unwrap());
        assert_eq!(stone.unwrap().score, 100);
    }

    #[test]
    fn a_score_table_keeps_whole_numbers_every_number_as_a_float_and_flags() {
        let lua = open_shen_lua::mlua::Lua::new();
        let params: open_shen_lua::mlua::Table = lua
            .load("{ coins = 3, last = 47.5, whole = 2.0, done = true, note = 'x', 9 }")
            .eval()
            .unwrap();
        let mut update = open_shen_world_play::ScoreUpdate::default();

        super::read_score_table(&mut update, &params);

        let numbers = [("coins", 3), ("whole", 2)].map(|(key, value)| (key.to_owned(), value));
        let floats = [("coins", 3.0), ("last", 47.5), ("whole", 2.0)];
        let floats = floats.map(|(key, value)| (key.to_owned(), value));
        assert_eq!(update.numbers, numbers.into());
        assert_eq!(update.floats, floats.into());
        assert_eq!(update.flags, [("done".to_owned(), true)].into());
    }

    #[test]
    fn a_score_table_keeps_strings_and_whole_number_lists() {
        let lua = open_shen_lua::mlua::Lua::new();
        let params: open_shen_lua::mlua::Table = lua
            .load("{ update_type = 'updateVisibleUidList', uid_list = { 2, 4 / 2, 1 }, none = {}, mixed = { 1, 'x' }, half = { 1.5 } }")
            .eval()
            .unwrap();
        let mut update = open_shen_world_play::ScoreUpdate::default();

        super::read_score_table(&mut update, &params);

        assert_eq!(update.text("update_type"), Some("updateVisibleUidList"));
        let lists = [("none", vec![]), ("uid_list", vec![2, 2, 1])];
        let lists = lists.map(|(key, list)| (key.to_owned(), list));
        assert_eq!(update.lists, lists.into());
    }
}
