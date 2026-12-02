//! The scene play battle calls on world-play's `scene_play`, as official `findScenePlayBattlePtr`.

use std::collections::{BTreeMap, BTreeSet};

use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, DropId, GadgetId, GroupId, RewardId, Uid};
use open_shen_world_gadget::{GeneralReward, RewardDrop};
use open_shen_world_group::api::spawn_by_config;
use open_shen_world_group::group::MemberKind;
use open_shen_world_play::PlayError;
use open_shen_world_play::scene_play::{self, BattleParam, ScenePlayBattle, UidOp};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "PrestartScenePlayBattle", prestart)?;
    bind(
        lua,
        lib,
        "CreateScenePlayGeneralRewardGadget",
        create_reward,
    )?;
    bind(lua, lib, "FailScenePlayBattle", fail)?;
    bind(lua, lib, "GetScenePlayBattleProgress", progress)?;
    bind(lua, lib, "GetScenePlayBattleStage", stage)?;
    bind(
        lua,
        lib,
        "GetScenePlayBattleStageBeginProgress",
        stage_begin,
    )?;
    bind(lua, lib, "GetScenePlayBattleType", kind)?;
    bind(lua, lib, "GetScenePlayBattleHostUid", host_uid)?;
    bind(lua, lib, "AddScenePlayBattleProgress", add_progress)?;
    bind(lua, lib, "GetScenePlayBattleUidValue", get_uid_value)?;
    bind(lua, lib, "SetScenePlayBattleUidValue", set_uid_value)?;
    bind(lua, lib, "ScenePlayBattleUidOp", uid_op)?;
    bind(
        lua,
        lib,
        "SetScenePlayBattlePlayTeamEntityGadgetId",
        set_team_entity_gadget,
    )
}

/// A battle official's lookup found: its scene, play and the group the call named.
struct Found {
    scene: Entity,
    play_id: u32,
    group: Entity,
}

/// `{ group_id, progress_stage, duration, start_cd, mode }`; a first threshold above 0 gets a 0.
fn prestart(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let found = find(cx, params.get("group_id").unwrap_or_default())?;
    let duration = whole_number(&params, "duration")?;
    let start_cd = whole_number(&params, "start_cd")?;
    let mut stages = params
        .get::<Value>("progress_stage")
        .ok()
        .and_then(|value| whole_list(&value))
        .filter(|stages| !stages.is_empty())
        .ok_or_else(|| bad("progress_stage", "missing or empty"))?;
    if stages[0] != 0 {
        stages.insert(0, 0);
    }
    if stages.windows(2).any(|pair| pair[1] <= pair[0]) {
        return Err(bad("progress_stage", "thresholds must rise"));
    }

    let param = BattleParam {
        duration,
        start_cd,
        progress_stages: stages,
        mode: params
            .get::<Option<u32>>("mode")
            .ok()
            .flatten()
            .unwrap_or(0),
    };
    scene_play::prestart(cx.world, found.scene, found.play_id, param).map_err(refused)?;
    Ok(0)
}

/// Official `createGeneralRewardGadget`: the entry's own reward config only, at its reward group.
fn create_reward(cx: &mut ScriptCx, params: Table) -> Result<i64, ScriptError> {
    let found = find(cx, params.get("group_id").unwrap_or_default())?;
    let config_id: u32 = params.get("config_id").unwrap_or_default();
    let entry_id = battle_of(cx, &found)?.play.entry_id;
    let data = cx.world.resource::<GameData>().0.clone();
    let Some(row) = data.dungeon().mp_play_groups.get(entry_id) else {
        return Err(bad("group_id", "the play's entry is not in the pack"));
    };
    if row.general_reward_config_id != ConfigId(config_id) {
        return Err(bad("config_id", "not the entry's general reward config"));
    }
    if row.is_direct_to_bag {
        return Ok(0);
    }

    let group = cx.load_group_in_scene(row.reward_group_id)?;
    let gadget = spawn_by_config(cx.world, group, MemberKind::Gadget, ConfigId(config_id))?;
    let column_drop = |level| row.reward_for(level).map(|column| column.drop_id);
    let player_drops = player_drops(cx.world, column_drop);
    let players: BTreeSet<Uid> = player_drops.keys().copied().collect();
    let reward = GeneralReward {
        player_drops,
        resin: row.resin_cost,
        ..GeneralReward::for_players(RewardId(0), players)
    };
    cx.world.entity_mut(gadget).insert(reward);

    Ok(0)
}

/// Each world player's column at its own world level; a player past the columns gets none.
fn player_drops(
    world: &World,
    column_drop: impl Fn(u32) -> Option<DropId>,
) -> BTreeMap<Uid, RewardDrop> {
    let mut drops = BTreeMap::new();
    for (uid, player) in world.resource::<PlayerIndex>().iter() {
        let level = world.get::<WorldLevel>(player).map_or(0, |level| level.0);
        let Some(drop_id) = column_drop(level) else {
            continue;
        };
        let drop = RewardDrop {
            drop_id: drop_id.0,
            drop_num: 1,
            ..RewardDrop::default()
        };
        drops.insert(uid, drop);
    }

    drops
}

fn fail(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    scene_play::fail(cx.world, found.scene, found.play_id).map_err(refused)?;
    Ok(0)
}

fn progress(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    Ok(battle_of(cx, &found)?.progress.into())
}

fn stage(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    let battle = battle_of(cx, &found)?;
    Ok(battle.param.stage(battle.progress))
}

fn stage_begin(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    let battle = battle_of(cx, &found)?;
    Ok(battle.param.stage_begin(battle.progress))
}

fn kind(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    let found = find(cx, group_id)?;
    Ok(OrZero(battle_of(cx, &found)?.kind.code().into()))
}

fn host_uid(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    let found = find(cx, group_id)?;
    Ok(OrZero(battle_of(cx, &found)?.owner.0.into()))
}

/// Official takes a whole number; `BigAster.lua` adds a float, read as one and cut toward 0.
fn add_progress(
    cx: &mut ScriptCx,
    (group_id, add_progress): (u32, f64),
) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    let add = add_progress as i64;
    let amount = u32::try_from(add.unsigned_abs()).unwrap_or(u32::MAX);

    let moved = if add >= 0 {
        scene_play::add_progress(cx.world, found.scene, found.play_id, amount)
    } else {
        scene_play::sub_progress(cx.world, found.scene, found.play_id, amount)
    };
    moved.map_err(refused)?;
    Ok(0)
}

fn get_uid_value(
    cx: &mut ScriptCx,
    (group_id, uid, key): (u32, u32, String),
) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    Ok(battle_of(cx, &found)?.uid_value(Uid(uid), &key))
}

fn set_uid_value(
    cx: &mut ScriptCx,
    (group_id, uid, key, value): (u32, u32, String, i64),
) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    scene_play::set_uid_value(cx.world, found.scene, found.play_id, Uid(uid), &key, value)
        .map_err(refused)?;
    Ok(0)
}

/// `(group_id, config_id, {uid}, op, param_str, {param}, {target}, param_index, param_duration)`.
type UidOpArguments = (u32, u32, Value, u32, String, Value, Value, u32, u32);

/// The lists are read before the battle is looked up, as official.
fn uid_op(cx: &mut ScriptCx, arguments: UidOpArguments) -> Result<i64, ScriptError> {
    let (group_id, config_id, uids, op, param_str, params, targets, index, duration) = arguments;
    let uids = whole_list(&uids)
        .filter(|uids| !uids.is_empty())
        .ok_or_else(|| bad("uid_list", "missing or empty"))?;
    let params = whole_list(&params).ok_or_else(|| bad("param_list", "not a list"))?;
    let targets = whole_list(&targets).ok_or_else(|| bad("param_target_list", "not a list"))?;
    let found = find(cx, group_id)?;

    let op = UidOp {
        config_id: ConfigId(config_id),
        uids: uids.into_iter().map(Uid).collect(),
        op,
        param_str,
        params,
        targets,
        index,
        duration,
    };
    scene_play::uid_op(cx.world, found.scene, found.play_id, found.group, op).map_err(refused)?;
    Ok(0)
}

fn set_team_entity_gadget(
    cx: &mut ScriptCx,
    (group_id, gadget_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let found = find(cx, group_id)?;
    let (scene, play_id) = (found.scene, found.play_id);
    scene_play::set_team_entity_gadget(cx.world, scene, play_id, GadgetId(gadget_id))
        .map_err(refused)?;
    Ok(0)
}

/// Official `findScenePlayBattlePtr`: the group (0 the frame's), the owner here, its play's battle.
fn find(cx: &mut ScriptCx, group_id: u32) -> Result<Found, ScriptError> {
    let named = match group_id {
        0 => cx.frame.group_id,
        other => GroupId(other),
    };
    let group = cx
        .load_group_or_own(GroupId(group_id))
        .map_err(|_| no_battle(named))?;
    if cx
        .world
        .resource::<PlayerIndex>()
        .get(cx.frame.owner_uid)
        .is_none()
    {
        return Err(no_battle(named));
    }
    let data = &cx.world.resource::<GameData>().0;
    let entry = data.dungeon().mp_play_entry_of_group(named);
    let Some(play_id) = entry.map(|entry| entry.play_id) else {
        return Err(no_battle(named));
    };

    let found = Found {
        scene: cx.frame.scene,
        play_id,
        group,
    };
    battle_of(cx, &found)?;
    Ok(found)
}

fn battle_of<'w>(cx: &'w ScriptCx, found: &Found) -> Result<&'w ScenePlayBattle, ScriptError> {
    scene_play::battle(cx.world, found.scene, found.play_id).ok_or(ScriptError::BadArgument {
        name: "group_id",
        message: format!("scene play {} has no battle", found.play_id),
    })
}

fn no_battle(group: GroupId) -> ScriptError {
    bad_owned(
        "group_id",
        format!("group {group} has no scene play battle"),
    )
}

fn refused(error: PlayError) -> ScriptError {
    bad_owned("group_id", error.to_string())
}

/// Official `getTableValue`: a missing or non-number key fails the call.
fn whole_number(params: &Table, key: &'static str) -> Result<u32, ScriptError> {
    match params.get::<Option<u32>>(key) {
        Ok(Some(value)) => Ok(value),
        _ => Err(bad(key, "missing or not a whole number")),
    }
}

/// Official `getTableValueAsVector`: a table of whole numbers; anything else fails.
fn whole_list(value: &Value) -> Option<Vec<u32>> {
    let Value::Table(table) = value else {
        return None;
    };
    table
        .sequence_values::<u32>()
        .collect::<Result<_, _>>()
        .ok()
}

fn bad(name: &'static str, message: &str) -> ScriptError {
    bad_owned(name, message.to_owned())
}

fn bad_owned(name: &'static str, message: String) -> ScriptError {
    ScriptError::BadArgument { name, message }
}

#[cfg(test)]
mod tests {
    use open_shen_world_play::scene_play::{
        BattleKind, BattleState, ScenePlayBattles, ScenePlayRef,
    };

    use super::*;
    use crate::testing::*;

    const NAMES: [&str; 13] = [
        "PrestartScenePlayBattle",
        "FailScenePlayBattle",
        "AddScenePlayBattleProgress",
        "GetScenePlayBattleProgress",
        "GetScenePlayBattleStage",
        "GetScenePlayBattleStageBeginProgress",
        "GetScenePlayBattleType",
        "GetScenePlayBattleHostUid",
        "GetScenePlayBattleUidValue",
        "SetScenePlayBattleUidValue",
        "ScenePlayBattleUidOp",
        "SetScenePlayBattlePlayTeamEntityGadgetId",
        "CreateScenePlayGeneralRewardGadget",
    ];

    /// A direct battle of scene play 2, its owner inside, so prepared at once.
    fn with_battle(body: &str) -> Harness {
        let mut harness = Harness::new(body);
        enable_battle(&mut harness);
        harness
    }

    fn enable_battle(harness: &mut Harness) {
        let scene = harness.scene();
        let play = ScenePlayRef {
            play_id: SCENE_PLAY,
            play_type: 2,
            entry_id: SCENE_PLAY,
        };
        scene_play::enable(&mut harness.world, scene, play, BattleKind::Direct).unwrap();
    }

    fn set_state(harness: &mut Harness, state: BattleState) {
        let scene = harness.scene();
        let mut battles = harness.world.get_mut::<ScenePlayBattles>(scene).unwrap();
        battles.0.get_mut(&SCENE_PLAY).unwrap().state = state;
    }

    /// Started, with thresholds 0, 100 and 200.
    fn start(harness: &mut Harness) {
        let scene = harness.scene();
        let mut battles = harness.world.get_mut::<ScenePlayBattles>(scene).unwrap();
        let battle = battles.0.get_mut(&SCENE_PLAY).unwrap();
        battle.state = BattleState::Start;
        battle.param.progress_stages = vec![0, 100, 200];
    }

    fn held(harness: &Harness) -> &ScenePlayBattle {
        scene_play::battle(&harness.world, harness.scene(), SCENE_PLAY).unwrap()
    }

    #[test]
    fn every_scene_play_battle_name_is_bound_before_its_first_call() {
        let mut body = String::from(
            "local held = {}\nfor name in pairs(ScriptLib) do held[name] = true end\n",
        );
        for name in NAMES {
            body += &format!("Record(context, held['{name}'] == true)\n");
        }

        assert_eq!(Harness::new(&body).call(), ["true"; 13]);
    }

    #[test]
    fn scene_play_battle_calls_answer_officials_failure_without_a_battle() {
        let mut body = String::new();
        for group in [0, 9, 133_001_413] {
            body += &format!(
                "Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                   {{ group_id = {group}, progress_stage = {{ 100, 200 }}, duration = 300 }}))\n\
                 Record(context, ScriptLib.FailScenePlayBattle(context, {group}))\n\
                 Record(context, ScriptLib.AddScenePlayBattleProgress(context, {group}, 30))\n\
                 Record(context, ScriptLib.AddScenePlayBattleProgress(context, {group}, -30))\n\
                 Record(context, ScriptLib.GetScenePlayBattleProgress(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleStage(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleStageBeginProgress(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleType(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleHostUid(context, {group}))\n\
                 Record(context, ScriptLib.GetScenePlayBattleUidValue(context, {group}, 1, 'e'))\n\
                 Record(context, ScriptLib.SetScenePlayBattleUidValue(context, {group}, 1, 'e', 5))\n\
                 Record(context, ScriptLib.ScenePlayBattleUidOp(context, {group}, 91, {{ 1 }}, 1, \
                   'clear_energy', {{}}, {{}}, 0, 0))\n\
                 Record(context, ScriptLib.SetScenePlayBattlePlayTeamEntityGadgetId(context, \
                   {group}, 70900361))\n\
                 Record(context, ScriptLib.CreateScenePlayGeneralRewardGadget(context, \
                   {{ group_id = {group}, config_id = 92 }}))\n"
            );
        }
        let answers = [
            "-1", "-1", "-1", "-1", "-1", "-1", "-1", "0", "0", "-1", "-1", "-1", "-1", "-1",
        ];

        assert_eq!(Harness::new(&body).call(), answers.repeat(3));
    }

    #[test]
    fn scene_play_battle_calls_answer_the_same_for_wrong_arguments() {
        let body = "Record(context, ScriptLib.AddScenePlayBattleProgress(context, 133001413, 2.5))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, 9))\n\
             Record(context, ScriptLib.ScenePlayBattleUidOp(context, 9, 91, {}, 1, 'x', {}, {}, 0, 0))\n\
             Record(context, ScriptLib.ScenePlayBattleUidOp(context, 0, 0, { 1 }, 1, 'x', {}))\n\
             Record(context, ScriptLib.GetScenePlayBattleType(context, 'nine'))\n\
             Record(context, ScriptLib.GetScenePlayBattleUidValue(context, 9, 1))";

        assert_eq!(
            Harness::new(body).call(),
            ["-1", "-1", "-1", "-1", "0", "-1"]
        );
    }

    #[test]
    fn the_calls_find_the_battle_of_the_play_naming_the_group_and_read_it() {
        let body = "Record(context, ScriptLib.GetScenePlayBattleType(context, 0))\n\
             Record(context, ScriptLib.GetScenePlayBattleHostUid(context, 9))\n\
             Record(context, ScriptLib.GetScenePlayBattleProgress(context, 0))\n\
             Record(context, ScriptLib.GetScenePlayBattleStage(context, 0))\n\
             Record(context, ScriptLib.SetScenePlayBattleUidValue(context, 0, 1, 'energy', 7))\n\
             Record(context, ScriptLib.GetScenePlayBattleUidValue(context, 0, 1, 'energy'))\n\
             Record(context, ScriptLib.GetScenePlayBattleUidValue(context, 0, 2, 'energy'))\n\
             Record(context, ScriptLib.SetScenePlayBattlePlayTeamEntityGadgetId(context, 0, 70210001))\n\
             Record(context, ScriptLib.SetScenePlayBattlePlayTeamEntityGadgetId(context, 0, 99))\n\
             Record(context, ScriptLib.ScenePlayBattleUidOp(context, 0, 91, { 1 }, 0, 'buff', {}, {}, 6, 0))";

        assert_eq!(
            with_battle(body).call(),
            ["1", "1", "0", "-1", "0", "7", "0", "0", "-1", "0"]
        );
    }

    #[test]
    fn prestart_reads_its_table_as_official_and_progress_moves_once_started() {
        let body = "Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                { group_id = 9, progress_stage = { 100, 100 }, duration = 60, start_cd = 0 }))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                { group_id = 9, progress_stage = { 100, 200 }, start_cd = 0 }))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                { group_id = 9, progress_stage = {}, duration = 60, start_cd = 0 }))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                { group_id = 9, progress_stage = { 100, 200 }, duration = 60, start_cd = 10 }))\n\
             Record(context, ScriptLib.PrestartScenePlayBattle(context, \
                { group_id = 9, progress_stage = { 100, 200 }, duration = 60, start_cd = 10 }))";
        let mut harness = with_battle(body);
        set_state(&mut harness, BattleState::Ready);

        assert_eq!(harness.call(), ["-1", "-1", "-1", "0", "-1"]);
        let scene = harness.scene();
        let battle = scene_play::battle(&harness.world, scene, SCENE_PLAY).unwrap();
        assert_eq!(battle.param.progress_stages, [0, 100, 200]);
        assert_eq!(battle.state, BattleState::Prestart);
    }

    #[test]
    fn a_started_battle_moves_its_progress_both_ways_and_fails_on_request() {
        let body = "Record(context, ScriptLib.AddScenePlayBattleProgress(context, 0, 150.7))\n\
             Record(context, ScriptLib.GetScenePlayBattleProgress(context, 0))\n\
             Record(context, ScriptLib.GetScenePlayBattleStage(context, 0))\n\
             Record(context, ScriptLib.GetScenePlayBattleStageBeginProgress(context, 0))\n\
             Record(context, ScriptLib.AddScenePlayBattleProgress(context, 0, -60))\n\
             Record(context, ScriptLib.GetScenePlayBattleProgress(context, 0))\n\
             Record(context, ScriptLib.FailScenePlayBattle(context, 0))\n\
             Record(context, ScriptLib.FailScenePlayBattle(context, 0))\n\
             Record(context, ScriptLib.GetScenePlayBattleType(context, 0))";
        let mut harness = with_battle(body);
        start(&mut harness);

        assert_eq!(
            harness.call(),
            [
                "0",
                "150",
                "1",
                "100",
                "0",
                "90",
                "0",
                "-1",
                "1",
                "result 0 0"
            ]
        );
    }

    #[test]
    fn a_win_from_lua_lets_the_result_handlers_read_the_uid_values_before_the_clear() {
        let body = "ScriptLib.SetScenePlayBattleUidValue(context, 0, 1, 'circle_ptr', 4)\n\
             Record(context, ScriptLib.AddScenePlayBattleProgress(context, 0, 200))";
        let mut harness = with_battle(body);
        start(&mut harness);

        assert_eq!(harness.call(), ["0", "result 1 4"]);
        assert_eq!(held(&harness).state, BattleState::None);
        assert_eq!(held(&harness).uid_value(OWNER, "circle_ptr"), 0);
    }

    #[test]
    fn an_interrupt_handler_failing_the_battle_settles_it_once() {
        let mut harness = with_battle("");
        start(&mut harness);
        let scene = harness.scene();

        scene_play::interrupt(&mut harness.world, scene, SCENE_PLAY).unwrap();

        assert_eq!(harness.call(), ["interrupt 0", "result 0 0"]);
        assert_eq!(held(&harness).state, BattleState::None);
    }

    #[test]
    fn the_general_reward_gadget_pays_each_player_the_column_of_their_own_world_level() {
        let body = "Record(context, ScriptLib.CreateScenePlayGeneralRewardGadget(context, \
                { group_id = 0, config_id = 92 }))\n\
             Record(context, ScriptLib.CreateScenePlayGeneralRewardGadget(context, \
                { group_id = 0, config_id = 93 }))";
        let mut harness = Harness::new(body);
        let players = [
            (harness.player(), 1),
            (harness.add_guest(GUEST), 0),
            (harness.add_guest(Uid(3)), 5),
        ];
        for (player, level) in players {
            harness.world.entity_mut(player).insert(WorldLevel(level));
        }
        // Enabled after the guests: a direct battle is interrupted when a second player enters.
        enable_battle(&mut harness);

        assert_eq!(harness.call(), ["-1", "0"]);
        let gadget = harness.gadget(FOUNDATION);
        let reward = harness.world.get::<GeneralReward>(gadget).unwrap();
        let drop = |column: usize| RewardDrop {
            drop_id: SCENE_PLAY_DROPS[column].0,
            drop_num: 1,
            ..RewardDrop::default()
        };
        let drops = BTreeMap::from([(OWNER, drop(1)), (GUEST, drop(0))]);
        assert_eq!(reward.player_drops, drops);
        assert_eq!(reward.drop, None);
        assert_eq!(reward.qualified, BTreeSet::from([OWNER, GUEST]));
        assert_eq!(reward.resin, 40);
    }
}
