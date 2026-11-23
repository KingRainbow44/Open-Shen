use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, GroupId, Uid};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::{member, spawn_by_config};
use open_shen_world_play::multistage::{self, mechanicus};

use crate::multistage::{no_play, refused};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddMechanicusBuildingPoints", add_building_points)?;
    bind(lua, lib, "GetMechanicusBuildingPoints", get_building_points)?;
    bind(lua, lib, "SetMechanicusMonsterPoolVec", set_monster_pool)?;
    bind(lua, lib, "GetMechanicusMonsterPoolVec", get_monster_pool)?;
    bind(lua, lib, "SetMechanicusChallengeState", set_challenge_state)?;
    bind(lua, lib, "CreateFoundation", create_foundation)?;
    bind(lua, lib, "CreateFoundations", no_tower_defense)?;
    bind(lua, lib, "AddChessBuildingPoints", no_tower_defense)?;
    bind(lua, lib, "GetChessBuildingPoints", no_chess_points)?;
    bind(lua, lib, "GetChessMonsterPoolIdVecByRound", no_chess_pool)?;
    bind(lua, lib, "SetChessMystery", no_tower_defense)?;
    bind(lua, lib, "AddIrodoriChessBuildingPoints", no_tower_defense)?;
    bind(lua, lib, "GetIrodoriChessBuildingPoints", no_chess_points)?;
    bind(lua, lib, "GetIrodoriChessSelectedCards", no_chess_pool)?;
    bind(lua, lib, "DestroyIrodoriChessTower", no_tower_defense)?;
    bind(
        lua,
        lib,
        "ForceSetIrodoriFoundationTowers",
        no_tower_defense,
    )?;
    bind(
        lua,
        lib,
        "AddIrodoriChessTowerServerGlobalValue",
        no_tower_defense,
    )
}

/// Official `findPlay<MechanicusMultistagePlay>`: the key alone, no group lookup.
fn mechanicus_play(cx: &ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let play = multistage::find(cx.world, cx.frame.scene, group_id, play_index);
    play.filter(|play| cx.world.get::<mechanicus::MechanicusPlay>(*play).is_some())
        .ok_or_else(|| no_play(group_id, play_index))
}

fn add_building_points(
    cx: &mut ScriptCx,
    (group_id, play_index, uid, delta): (u32, u32, u32, i32),
) -> Result<i64, ScriptError> {
    let play = mechanicus_play(cx, group_id, play_index)?;
    mechanicus::add_building_points(cx.world, play, Uid(uid), delta).map_err(refused)?;
    Ok(0)
}

fn get_building_points(
    cx: &mut ScriptCx,
    (group_id, play_index, uid): (u32, u32, u32),
) -> Result<OrZero, ScriptError> {
    let play = mechanicus_play(cx, group_id, play_index)?;
    let points = mechanicus::building_points(cx.world, play, Uid(uid));
    Ok(OrZero(points.into()))
}

/// The pool is read before the play, as official.
fn set_monster_pool(
    cx: &mut ScriptCx,
    (group_id, play_index, pool): (u32, u32, Vec<u32>),
) -> Result<i64, ScriptError> {
    let play = mechanicus_play(cx, group_id, play_index)?;
    mechanicus::set_monster_pool(cx.world, play, pool);
    Ok(0)
}

fn get_monster_pool(
    cx: &mut ScriptCx,
    (group_id, play_index): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let play = mechanicus_play(cx, group_id, play_index)?;
    Ok(mechanicus::monster_pool(cx.world, play).unwrap_or_default())
}

/// Official looks among picked cards; `InBattleMechanicusPickCardReq` has no 7.2 command.
fn set_challenge_state(
    cx: &mut ScriptCx,
    (group_id, play_index, card_id, _effect_id, _state): (u32, u32, i32, i32, i32),
) -> Result<i64, ScriptError> {
    mechanicus_play(cx, group_id, play_index)?;
    Err(ScriptError::BadArgument {
        name: "card_id",
        message: format!("no player picked card {card_id}"),
    })
}

/// `point_config_id` feeds the gadget's foundation part, which is not built.
fn create_foundation(
    cx: &mut ScriptCx,
    (_params, config_id, _point_config_id, main_group_id, play_index): (Value, u32, u32, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    mechanicus_play(cx, main_group_id, play_index)?;
    let config_id = ConfigId(config_id);
    if member(cx.world, group, MemberKind::Gadget, config_id).is_some() {
        return Err(ScriptError::BadArgument {
            name: "config_id",
            message: "already spawned".into(),
        });
    }
    spawn_by_config(cx.world, group, MemberKind::Gadget, config_id)?;
    Ok(0)
}

/// Only official's chess and Irodori plays carry a tower defense part, and neither is built.
fn no_tower_defense_play() -> ScriptError {
    ScriptError::BadArgument {
        name: "play_index",
        message: "no tower defense play: chess and Irodori chess are not built".to_owned(),
    }
}

fn no_tower_defense(_: &mut ScriptCx, _: MultiValue) -> Result<i64, ScriptError> {
    Err(no_tower_defense_play())
}

fn no_chess_points(_: &mut ScriptCx, _: MultiValue) -> Result<OrZero, ScriptError> {
    Err(no_tower_defense_play())
}

fn no_chess_pool(_: &mut ScriptCx, _: MultiValue) -> Result<Vec<u32>, ScriptError> {
    Err(no_tower_defense_play())
}

#[cfg(test)]
mod tests {
    use crate::testing::*;

    const INIT: &str = "ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 })";

    fn mechanicus_dungeon(body: &str) -> Harness {
        let mut harness = Harness::new(&format!("{INIT}\n{body}"));
        harness.make_dungeon();
        harness
    }

    #[test]
    fn mechanicus_init_reads_its_table_and_needs_a_dungeon() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 }))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 2, 1, { rounds = 3 }, { 1 }))
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 3, 1, { rounds = 3, init_building_points = 400 }, { 1, 77 }))
            Record(context, ScriptLib.GetMechanicusBuildingPoints(context, 9, 1, 1))
            "#,
        );

        let open_world = harness.call();
        harness.make_dungeon();

        assert_eq!(open_world, ["-1", "-1", "-1", "0"]);
        assert_eq!(harness.call(), ["0", "-1", "-1", "400"]);
    }

    #[test]
    fn mechanicus_building_points_are_added_subtracted_and_read() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 1, 5))
            ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 })
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 1, 100))
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 1, -450))
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 1, -51))
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 77, 1))
            Record(context, ScriptLib.GetMechanicusBuildingPoints(context, 9, 1, 1))
            Record(context, ScriptLib.GetMechanicusBuildingPoints(context, 9, 1, 77))
            Record(context, ScriptLib.GetMechanicusBuildingPoints(context, 9, 2, 1))
            "#,
        );
        harness.make_dungeon();

        let expected = ["-1", "0", "0", "-1", "-1", "50", "0", "0"];
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn the_mechanicus_monster_pool_is_set_and_read_whole() {
        let mut harness = Harness::new(
            r#"
            Record(context, #ScriptLib.GetMechanicusMonsterPoolVec(context, 9, 1))
            Record(context, ScriptLib.SetMechanicusMonsterPoolVec(context, 9, 1, { 3, 1, 2 }))
            ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 })
            Record(context, ScriptLib.SetMechanicusMonsterPoolVec(context, 9, 1, { 3, "x" }))
            Record(context, ScriptLib.SetMechanicusMonsterPoolVec(context, 9, 1, { 3, 1, 2 }))
            Record(context, table.concat(ScriptLib.GetMechanicusMonsterPoolVec(context, 9, 1), ","))
            Record(context, #ScriptLib.GetMechanicusMonsterPoolVec(context, 9, 2))
            "#,
        );
        harness.make_dungeon();

        assert_eq!(harness.call(), ["0", "-1", "-1", "0", "3,1,2", "0"]);
    }

    #[test]
    fn set_mechanicus_challenge_state_finds_no_card() {
        let mut harness = mechanicus_dungeon(
            r#"
            Record(context, ScriptLib.SetMechanicusChallengeState(context, 9, 1, 101, 1001, 3))
            Record(context, ScriptLib.SetMechanicusChallengeState(context, 9, 2, 101, 1001, 3))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "-1"]);
    }

    #[test]
    fn create_foundation_spawns_into_the_frames_group_under_the_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.CreateFoundation(context, {}, 93, 0, 9, 1))
            ScriptLib.InitSceneMultistagePlay(context, 1, 1, { rounds = 3, init_building_points = 400 }, { 1 })
            Record(context, ScriptLib.CreateFoundation(context, {}, 93, 0, 9, 2))
            Record(context, ScriptLib.CreateFoundation(context, {}, 93, 0, 9, 1))
            Record(context, ScriptLib.CreateFoundation(context, {}, 93, 0, 9, 1))
            Record(context, ScriptLib.CreateFoundation(context, {}, 94, 0, 9, 1))
            "#,
        );
        harness.make_dungeon();

        assert_eq!(harness.call(), ["-1", "-1", "0", "-1", "-1"]);
        harness.gadget(FOUNDATION);
    }

    #[test]
    fn the_chess_and_foundation_calls_answer_officials_failure() {
        let mut harness = mechanicus_dungeon(
            r#"
            Record(context, ScriptLib.AddChessBuildingPoints(context, 9, 1, 1, 5))
            Record(context, ScriptLib.GetChessBuildingPoints(context, 9, 1, 1))
            Record(context, #ScriptLib.GetChessMonsterPoolIdVecByRound(context, 9, 1, 1))
            Record(context, ScriptLib.SetChessMystery(context, 9, 1, { entrance_point_map = {} }))
            Record(context, ScriptLib.CreateFoundations(context, { [93] = 1 }, 9, 1))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "0", "0", "-1", "-1"]);
    }

    #[test]
    fn the_irodori_chess_calls_answer_officials_failure() {
        let mut harness = mechanicus_dungeon(
            r#"
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 2, 6, {}, { 1 }))
            Record(context, ScriptLib.AddIrodoriChessBuildingPoints(context, 9, 1, 5))
            Record(context, ScriptLib.GetIrodoriChessBuildingPoints(context, 9, 1))
            Record(context, #ScriptLib.GetIrodoriChessSelectedCards(context, 9, 1))
            Record(context, ScriptLib.DestroyIrodoriChessTower(context, 0, 9, 1))
            Record(context, ScriptLib.ForceSetIrodoriFoundationTowers(context, { [93] = 1 }, 9, 1))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 70350413, { SGV_AttackDamageLevel = 1 }))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "-1", "0", "0", "-1", "-1", "-1"]);
    }
}
