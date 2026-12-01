use std::collections::BTreeMap;

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, MultiValue, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityId, GroupId, Uid};
use open_shen_world_group::group::{Group, MemberKind};
use open_shen_world_group::{member, spawn_by_config};
use open_shen_world_play::multistage::chess::{self, ChessMystery, ChessPlay};
use open_shen_world_play::multistage::foundation;
use open_shen_world_play::multistage::irodori_chess::{self, IrodoriChessPlay};
use open_shen_world_play::multistage::{self, mechanicus};
use tracing::warn;

use crate::multistage::{no_play, refused};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "AddMechanicusBuildingPoints", add_building_points)?;
    bind(lua, lib, "GetMechanicusBuildingPoints", get_building_points)?;
    bind(lua, lib, "SetMechanicusMonsterPoolVec", set_monster_pool)?;
    bind(lua, lib, "GetMechanicusMonsterPoolVec", get_monster_pool)?;
    bind(lua, lib, "SetMechanicusChallengeState", set_challenge_state)?;
    bind(lua, lib, "CreateFoundation", create_foundation)?;
    bind(lua, lib, "CreateFoundations", create_foundations)?;
    bind(lua, lib, "AddChessBuildingPoints", add_chess_points)?;
    bind(lua, lib, "GetChessBuildingPoints", get_chess_points)?;
    bind(
        lua,
        lib,
        "GetChessMonsterPoolIdVecByRound",
        chess_monster_pools,
    )?;
    bind(lua, lib, "SetChessMystery", set_chess_mystery)?;
    bind(
        lua,
        lib,
        "AddIrodoriChessBuildingPoints",
        add_irodori_points,
    )?;
    bind(
        lua,
        lib,
        "GetIrodoriChessBuildingPoints",
        get_irodori_points,
    )?;
    bind(
        lua,
        lib,
        "GetIrodoriChessSelectedCards",
        irodori_selected_cards,
    )?;
    bind(lua, lib, "DestroyIrodoriChessTower", destroy_irodori_tower)?;
    bind(
        lua,
        lib,
        "ForceSetIrodoriFoundationTowers",
        no_foundation_towers,
    )?;
    bind(
        lua,
        lib,
        "AddIrodoriChessTowerServerGlobalValue",
        add_irodori_tower_values,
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

/// Official mechanicus is no tower play, so its foundation builds nothing.
fn create_foundation(
    cx: &mut ScriptCx,
    (_params, config_id, point_config_id, main_group_id, play_index): (Value, u32, u32, u32, u32),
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
    let gadget = spawn_by_config(cx.world, group, MemberKind::Gadget, config_id)?;
    foundation::attach(cx.world, gadget, point_config_id, None);
    Ok(0)
}

/// Official `TowerDefensePlayBase::createFoundations`; a gadget or point the group lacks is skipped.
fn create_foundations(
    cx: &mut ScriptCx,
    (config_to_point, main_group_id, play_index): (BTreeMap<u32, u32>, u32, u32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let play = tower_defense_play(cx, main_group_id, play_index)?;
    let script = cx
        .world
        .get::<Group>(group)
        .map(|held| held.script.clone())
        .ok_or(ScriptError::NoGroup(cx.frame.group_id))?;

    for (config_id, point_id) in config_to_point {
        let config_id = ConfigId(config_id);
        let has_gadget = script
            .gadgets
            .iter()
            .any(|gadget| gadget.config_id == config_id);
        let has_point = script
            .points
            .iter()
            .any(|point| point.config_id.0 == point_id);
        if !has_gadget || !has_point {
            warn!("foundation {config_id:?} or its point {point_id} is not in the group");
            continue;
        }
        match spawn_by_config(cx.world, group, MemberKind::Gadget, config_id) {
            Ok(gadget) => foundation::attach(cx.world, gadget, point_id, Some(play)),
            Err(error) => warn!("foundation {config_id:?} not created: {error}"),
        }
    }

    Ok(0)
}

/// Official `findComp<TowerDefensePlayBase>`: only the chess and Irodori chess plays carry one.
fn tower_defense_play(
    cx: &ScriptCx,
    group_id: u32,
    play_index: u32,
) -> Result<Entity, ScriptError> {
    chess_play(cx, group_id, play_index).or_else(|_| irodori_play(cx, group_id, play_index))
}

/// Official `findPlay<ChessMultistagePlay>`, which also answers its `TowerDefensePlay` lookups.
fn chess_play(cx: &ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let play = multistage::find(cx.world, cx.frame.scene, group_id, play_index);
    play.filter(|play| cx.world.get::<ChessPlay>(*play).is_some())
        .ok_or_else(|| no_play(group_id, play_index))
}

/// Official answers `subBuildingPoints`' own code, 9254 for too few points.
fn add_chess_points(
    cx: &mut ScriptCx,
    (group_id, play_index, uid, delta): (u32, u32, u32, i32),
) -> Result<i64, ScriptError> {
    let play = chess_play(cx, group_id, play_index)?;
    let added = chess::add_building_points(cx.world, play, Uid(uid), delta);
    Ok(added.err().map_or(0, |code| code.0.into()))
}

fn get_chess_points(
    cx: &mut ScriptCx,
    (group_id, play_index, uid): (u32, u32, u32),
) -> Result<OrZero, ScriptError> {
    let play = chess_play(cx, group_id, play_index)?;
    let points = chess::building_points(cx.world, play, Uid(uid));
    Ok(OrZero(points.into()))
}

fn chess_monster_pools(
    cx: &mut ScriptCx,
    (group_id, play_index, round): (u32, u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    let play = chess_play(cx, group_id, play_index)?;
    Ok(chess::monster_pools(cx.world, play, round))
}

fn set_chess_mystery(
    cx: &mut ScriptCx,
    (group_id, play_index, params): (u32, u32, Table),
) -> Result<i64, ScriptError> {
    let play = chess_play(cx, group_id, play_index)?;
    let mystery = read_mystery(&params).map_err(|error| ScriptError::BadArgument {
        name: "param_table",
        message: error.to_string(),
    })?;
    chess::set_mystery(cx.world, play, mystery);
    Ok(0)
}

/// `{ entrance_point_map, exit_point_id_list, entrance_detail_list = { { round,
/// pool_info_list = { { pool_id, entrance_point_id } } } } }`, every key required.
fn read_mystery(params: &Table) -> mlua::Result<ChessMystery> {
    let mut mystery = ChessMystery {
        entrance_points: params.get("entrance_point_map")?,
        exit_point_ids: params.get("exit_point_id_list")?,
        ..ChessMystery::default()
    };
    let details: Vec<Table> = params.get("entrance_detail_list")?;
    for detail in details {
        let round: u32 = detail.get("round")?;
        let infos: Vec<Table> = detail.get("pool_info_list")?;
        let pools = mystery.pools.entry(round).or_default();
        for info in infos {
            pools.push((info.get("pool_id")?, info.get("entrance_point_id")?));
        }
    }

    Ok(mystery)
}

/// Official `findPlay<IrodoriChessMultistagePlay>`.
fn irodori_play(cx: &ScriptCx, group_id: u32, play_index: u32) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let play = multistage::find(cx.world, cx.frame.scene, group_id, play_index);
    play.filter(|play| cx.world.get::<IrodoriChessPlay>(*play).is_some())
        .ok_or_else(|| no_play(group_id, play_index))
}

/// Official answers `subBuildingPoints`' own code, 9254 for too few points.
fn add_irodori_points(
    cx: &mut ScriptCx,
    (group_id, play_index, delta): (u32, u32, i32),
) -> Result<i64, ScriptError> {
    let play = irodori_play(cx, group_id, play_index)?;
    let added = irodori_chess::add_building_points(cx.world, play, delta);
    Ok(added.err().map_or(0, |code| code.0.into()))
}

fn get_irodori_points(
    cx: &mut ScriptCx,
    (group_id, play_index): (u32, u32),
) -> Result<OrZero, ScriptError> {
    let play = irodori_play(cx, group_id, play_index)?;
    let points = irodori_chess::building_points(cx.world, play);
    Ok(OrZero(points.into()))
}

fn irodori_selected_cards(
    cx: &mut ScriptCx,
    (main_group_id, play_index): (u32, u32),
) -> Result<Vec<u32>, ScriptError> {
    cx.group()?;
    let play = irodori_play(cx, main_group_id, play_index)?;
    Ok(irodori_chess::selected_cards(cx.world, play))
}

fn destroy_irodori_tower(
    cx: &mut ScriptCx,
    (entity_id, main_group_id, play_index): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    cx.group()?;
    irodori_play(cx, main_group_id, play_index)?;
    let gadget =
        cx.scene_entity(EntityId::from_raw(entity_id))
            .ok_or(ScriptError::BadArgument {
                name: "entity_id",
                message: format!("no entity {entity_id} in this scene"),
            })?;
    irodori_chess::destroy_tower(cx.world, gadget).map_err(refused)?;
    Ok(0)
}

/// Official `forceSetFoundationTowers` is not built.
fn no_foundation_towers(_: &mut ScriptCx, _: MultiValue) -> Result<i64, ScriptError> {
    Err(ScriptError::BadArgument {
        name: "config_id_to_gear",
        message: "the Irodori foundation towers are not built".to_owned(),
    })
}

fn add_irodori_tower_values(
    cx: &mut ScriptCx,
    (main_group_id, play_index, gadget_id, values): (u32, u32, u32, BTreeMap<String, f32>),
) -> Result<i64, ScriptError> {
    cx.group()?;
    let play = irodori_play(cx, main_group_id, play_index)?;
    irodori_chess::add_tower_values(cx.world, play, gadget_id, values).map_err(refused)?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use open_shen_world_play::multistage::foundation::Foundation;

    use super::*;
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
        let gadget = harness.gadget(FOUNDATION);
        let foundation = harness.world.get::<Foundation>(gadget).unwrap();
        assert_eq!((foundation.point_config_id, foundation.play), (0, None));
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

    const CHESS_INIT: &str =
        "ScriptLib.InitSceneMultistagePlay(context, 1, 5, { rounds = 3 }, { 1 })";

    fn chess_dungeon(body: &str) -> Harness {
        let mut harness = Harness::new(&format!("{CHESS_INIT}\n{body}"));
        harness.make_chess_dungeon();
        harness
    }

    #[test]
    fn chess_points_start_at_the_level_row_and_answer_officials_codes() {
        let mut harness = chess_dungeon(
            r#"
            Record(context, ScriptLib.GetChessBuildingPoints(context, 9, 1, 1))
            Record(context, ScriptLib.AddChessBuildingPoints(context, 9, 1, 1, 100))
            Record(context, ScriptLib.AddChessBuildingPoints(context, 9, 1, 1, -1000))
            Record(context, ScriptLib.AddChessBuildingPoints(context, 9, 1, 1, -300))
            Record(context, ScriptLib.AddChessBuildingPoints(context, 9, 1, 77, 5))
            Record(context, ScriptLib.GetChessBuildingPoints(context, 9, 1, 1))
            Record(context, ScriptLib.GetChessBuildingPoints(context, 9, 2, 1))
            Record(context, ScriptLib.AddMechanicusBuildingPoints(context, 9, 1, 1, 5))
            "#,
        );

        let expected = ["800", "0", "9254", "0", "0", "600", "0", "-1"];
        assert_eq!(harness.call(), expected);
    }

    #[test]
    fn the_chess_ban_card_tag_list_reaches_the_play_pools() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 5, { rounds = 3, ban_card_tag_list = { 0, 4 } }, { 1 })
            "#,
        );
        harness.make_chess_dungeon();
        harness.call();

        let scene = harness.scene();
        let play = multistage::find(&harness.world, scene, CONTROL_GROUP, 1).unwrap();
        let chess = harness.world.get::<ChessPlay>(play).unwrap();
        assert_eq!(chess.ban_card_tags, [0, 4].into());
        assert!(chess.cards.active_pools.values().all(Vec::is_empty));
    }

    #[test]
    fn a_sparse_chess_ban_card_tag_list_keeps_every_tag() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 5, { rounds = 3, ban_card_tag_list = { [2] = 4 } }, { 1 })
            "#,
        );
        harness.make_chess_dungeon();
        harness.call();

        let scene = harness.scene();
        let play = multistage::find(&harness.world, scene, CONTROL_GROUP, 1).unwrap();
        let chess = harness.world.get::<ChessPlay>(play).unwrap();
        assert_eq!(chess.ban_card_tags, [4].into());
    }

    #[test]
    fn the_chess_mystery_gives_each_rounds_pools_and_needs_every_key() {
        let mut harness = chess_dungeon(
            r#"
            local mystery = {
                entrance_point_map = { [1] = 11, [2] = 12 },
                exit_point_id_list = { 21 },
                entrance_detail_list = {
                    { round = 1, pool_info_list = { { pool_id = 303, entrance_point_id = 11 }, { pool_id = 301, entrance_point_id = 12 } } },
                    { round = 2, pool_info_list = { { pool_id = 305, entrance_point_id = 11 } } },
                },
            }
            Record(context, ScriptLib.SetChessMystery(context, 9, 1, { exit_point_id_list = {} }))
            Record(context, ScriptLib.SetChessMystery(context, 9, 1, mystery))
            Record(context, table.concat(ScriptLib.GetChessMonsterPoolIdVecByRound(context, 9, 1, 1), ","))
            Record(context, table.concat(ScriptLib.GetChessMonsterPoolIdVecByRound(context, 9, 1, 2), ","))
            Record(context, #ScriptLib.GetChessMonsterPoolIdVecByRound(context, 9, 1, 3))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "0", "303,301", "305", "0"]);
    }

    #[test]
    fn create_foundations_spawns_each_named_gadget_with_a_point_under_a_chess_play() {
        let mut harness = Harness::new(
            r#"
            Record(context, ScriptLib.CreateFoundations(context, { [93] = 901 }, 9, 1))
            ScriptLib.InitSceneMultistagePlay(context, 1, 5, { rounds = 3 }, { 1 })
            Record(context, ScriptLib.CreateFoundations(context, { [93] = "x" }, 9, 1))
            Record(context, ScriptLib.CreateFoundations(context, { [93] = 901 }, 9, 2))
            Record(context, ScriptLib.CreateFoundations(context, { [94] = 901, [93] = 901 }, 9, 1))
            "#,
        );
        harness.make_chess_dungeon();

        assert_eq!(harness.call(), ["-1", "-1", "-1", "0"]);
        let gadget = harness.gadget(FOUNDATION);
        let foundation = harness.world.get::<Foundation>(gadget).unwrap();
        assert_eq!(foundation.point_config_id, 901);
        assert!(foundation.play.is_some());
    }

    #[test]
    fn create_foundations_skips_a_gadget_without_its_point() {
        let mut harness = Harness::new(
            r#"
            ScriptLib.InitSceneMultistagePlay(context, 1, 5, { rounds = 3 }, { 1 })
            Record(context, ScriptLib.CreateFoundations(context, { [93] = 999 }, 9, 1))
            "#,
        );
        harness.make_chess_dungeon();

        assert_eq!(harness.call(), ["0"]);
        assert!(harness.find_gadget(FOUNDATION).is_none());
    }

    #[test]
    fn the_irodori_chess_calls_answer_officials_failure_without_the_play() {
        let mut harness = mechanicus_dungeon(
            r#"
            Record(context, ScriptLib.InitSceneMultistagePlay(context, 2, 6, {}, { 1 }))
            Record(context, ScriptLib.AddIrodoriChessBuildingPoints(context, 9, 1, 5))
            Record(context, ScriptLib.GetIrodoriChessBuildingPoints(context, 9, 1))
            Record(context, #ScriptLib.GetIrodoriChessSelectedCards(context, 9, 1))
            Record(context, ScriptLib.DestroyIrodoriChessTower(context, 0, 9, 1))
            Record(context, ScriptLib.ForceSetIrodoriFoundationTowers(context, { [93] = 1 }, 9, 1))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 70210002, { SGV_AttackDamageLevel = 1 }))
            "#,
        );

        assert_eq!(harness.call(), ["-1", "-1", "0", "0", "-1", "-1", "-1"]);
    }

    const IRODORI_INIT: &str = "ScriptLib.InitSceneMultistagePlay(context, 1, 6, {}, { 1 })";

    #[test]
    fn irodori_chess_points_cards_and_tower_values_read_the_play() {
        let mut harness = Harness::new(&format!(
            r#"{IRODORI_INIT}
            Record(context, ScriptLib.GetIrodoriChessBuildingPoints(context, 9, 1))
            Record(context, ScriptLib.AddIrodoriChessBuildingPoints(context, 9, 1, 100))
            Record(context, ScriptLib.AddIrodoriChessBuildingPoints(context, 9, 1, -5000))
            Record(context, ScriptLib.GetIrodoriChessBuildingPoints(context, 9, 1))
            Record(context, table.concat(ScriptLib.GetIrodoriChessSelectedCards(context, 9, 1), ","))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 70210002, {{ SGV_AttackDamageLevel = 1 }}))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 70210001, {{ SGV_AttackDamageLevel = 1 }}))
            Record(context, ScriptLib.ForceSetIrodoriFoundationTowers(context, {{ [93] = 1 }}, 9, 1))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 0, {{ SGV_AttackRatioUp = 1 }}))
            Record(context, ScriptLib.AddIrodoriChessTowerServerGlobalValue(context, 9, 1, 0, {{ [""] = 1 }}))
            "#
        ));
        harness.make_irodori_dungeon();

        let expected = ["600", "0", "9254", "700", "7,9", "0", "-1", "-1", "0", "-1"];
        assert_eq!(harness.call(), expected);
    }
}
