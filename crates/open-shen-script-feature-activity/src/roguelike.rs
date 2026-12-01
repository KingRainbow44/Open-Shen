use open_shen_ecs::prelude::*;
use open_shen_feature_activity::ActivityDungeon;
use open_shen_feature_activity::dungeon_context::opening_of_type;
use open_shen_feature_activity::rogue_diary::progress_stage;
use open_shen_feature_activity::rogue_diary_run::{finish_room, round_and_room};
use open_shen_feature_activity::roguelike_card::{self, CardRoomDone, RoguelikeValues, TeamValue};
use open_shen_feature_activity::roguelike_cell::{self, CellStateEvent};
use open_shen_feature_activity::roguelike_run::EnterRoguelikeNextLevel;
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_resources::NewActivityType;
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{GroupId, Uid};
use open_shen_world_ability::values::{add_server_global_value, set_server_global_value};
use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene, settle};
use open_shen_world_group::api::find_group;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise_now};
use tracing::debug;

use crate::mist_trial::team_entity;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "DisableRoguelikeTrapBySgv", disable_trap)?;
    bind(lua, lib, "DoRoguelikeCardGachaByLua", card_gacha)?;
    bind(lua, lib, "EnterRogueCell", enter_cell)?;
    bind(lua, lib, "EnterRogueDungeonNextLevel", enter_next_level)?;
    bind(
        lua,
        lib,
        "FinishRogueDiaryDungeonSingleRoom",
        finish_diary_room,
    )?;
    bind(lua, lib, "GetRogueCellState", cell_state)?;
    bind(lua, lib, "GetRogueDiaryDungeonStage", diary_stage)?;
    bind(lua, lib, "GetRogueDiaryRoundAndRoom", diary_round_and_room)?;
    bind(
        lua,
        lib,
        "IsRogueBossCellPrevCellFinish",
        boss_cell_prev_cell_finish,
    )?;
    bind(lua, lib, "SetRogueCellState", set_cell_state)?;
    bind(lua, lib, "TriggerRoguelikeCurseByLua", trigger_curse)
}

/// Official `enterCell`; 0 without the scene owner.
fn enter_cell(cx: &mut ScriptCx, group_id: u32) -> Result<i64, ScriptError> {
    let Some(owner) = level_owner(cx)? else {
        return Ok(0);
    };
    roguelike_cell::enter_cell(cx.world, owner, group_id).map_err(|_| no_such_cell())?;
    Ok(0)
}

/// Official `getCellStateByScript`; every failure reads 0.
fn cell_state(cx: &mut ScriptCx, group_id: u32) -> Result<OrZero, ScriptError> {
    let owner = level_owner(cx)?.ok_or_else(no_such_cell)?;
    let state = roguelike_cell::cell_state(cx.world, owner, group_id);
    let state = state.ok_or_else(no_such_cell)?;
    Ok(OrZero(i64::from(state)))
}

/// Official `setCellStateByScript`; from Lua its event is queued, so the state applies first.
fn set_cell_state(cx: &mut ScriptCx, (group_id, state): (u32, u32)) -> Result<i64, ScriptError> {
    let Some(owner) = level_owner(cx)? else {
        return Ok(0);
    };
    let event = roguelike_cell::script_state_event(cx.world, owner, group_id, state);
    let Some(event) = event.map_err(|_| no_such_cell())? else {
        return Ok(0);
    };
    raise_state_change(cx.world, cx.frame.scene, cx.frame.owner_uid, event);
    roguelike_cell::change_cell_state(cx.world, owner, event, None)
        .map_err(|_| refused("the roguelike room cannot take that state"))?;
    Ok(0)
}

/// Official `EVENT_ROGUE_CELL_STATE_CHANGE`; a group not loaded misses it, as official's does.
fn raise_state_change(world: &mut World, scene: Entity, uid: Uid, event: CellStateEvent) {
    let Some(group) = find_group(world, scene, GroupId(event.group_id)) else {
        return debug!("roguelike room group {} is not loaded", event.group_id);
    };
    let evt = ScriptEvent {
        param1: event.state.into(),
        param2: event.pool.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    let kind = EventType::RogueCellStateChange;
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

/// Official `causeDungeonSuccessAndEnterNext`: the level settles won, the seam enters the next.
fn enter_next_level(cx: &mut ScriptCx, (): ()) -> Result<i64, ScriptError> {
    in_dungeon(cx)?;
    let scene = cx.frame.scene;
    if !matches!(
        cx.world.get::<ActivityDungeon>(scene),
        Some(ActivityDungeon::Roguelike(_))
    ) {
        return Err(refused("not a roguelike level"));
    }
    opening_roguelike(cx)?;
    let instance = cx.world.get::<DungeonScene>(scene);
    if instance.is_some_and(|instance| matches!(instance.phase, DungeonPhase::Settled(_))) {
        return Err(refused("the roguelike level has already settled"));
    }

    settle(cx.world, scene, DungeonOutcome::Success);
    let uid = cx.frame.owner_uid;
    request(cx.world, EnterRoguelikeNextLevel { uid });
    Ok(0)
}

/// Official `isAllCellFinishedBeforeBoss`, asked of any dungeon's owner.
fn boss_cell_prev_cell_finish(cx: &mut ScriptCx, (): ()) -> Result<bool, ScriptError> {
    opening_roguelike(cx)?;
    let owner = scene_owner(cx)?;
    Ok(roguelike_cell::boss_prev_cells_finished(cx.world, owner))
}

/// Official `doRoguelikeDungeonCardByLua`: the frame's won room draws its cards.
fn card_gacha(cx: &mut ScriptCx, _uid: Value) -> Result<i64, ScriptError> {
    cx.group()?;
    if !owner_found(opening_roguelike(cx))? {
        return Ok(0);
    }
    let owner = scene_owner(cx)?;
    let group_id = cx.frame.group_id.0;

    let drawn = roguelike_card::draw_cards(cx.world, owner, group_id);
    let drawn = drawn.map_err(|_| refused("no won roguelike room of this group can draw"))?;
    if let Some(done) = drawn.replaced {
        finish_card_room(cx.world, cx.frame.scene, cx.frame.owner_uid, owner, done);
    }
    match drawn.cards {
        Some(_) => Ok(0),
        None => Err(refused("the roguelike room's cards could not be drawn")),
    }
}

/// Official `afterDrawCard`: the room's `FINISH`, then `EVENT_ROGUE_CELL_FINISH_SELECT_CARD`.
fn finish_card_room(world: &mut World, scene: Entity, uid: Uid, owner: Entity, done: CardRoomDone) {
    let Some(event) = done.state else {
        return;
    };
    raise_state_change(world, scene, uid, event);
    if let Err(retcode) = roguelike_cell::change_cell_state(world, owner, event, None) {
        return debug!(
            "roguelike room {} did not finish: {retcode:?}",
            done.cell_id
        );
    }

    let Some(group) = find_group(world, scene, GroupId(done.group_id)) else {
        return debug!("roguelike room group {} is not loaded", done.group_id);
    };
    let evt = ScriptEvent {
        param1: done.cell_id.into(),
        uid: Some(uid),
        ..ScriptEvent::default()
    };
    let kind = EventType::RogueCellFinishSelectCard;
    raise_now(world, GroupEvent::new(kind, GroupTarget::Group(group), evt));
}

/// Official discards the activity's answer: past the scene and activity lookups it is 0.
fn trigger_curse(cx: &mut ScriptCx, _uid: Value) -> Result<i64, ScriptError> {
    if !owner_found(opening_roguelike(cx))? {
        return Ok(0);
    }
    let owner = scene_owner(cx)?;

    match roguelike_card::trigger_curse(cx.world, owner) {
        Ok(values) => set_run_values(cx.world, cx.frame.scene, cx.frame.owner_uid, &values),
        Err(retcode) => debug!("roguelike curse not triggered: {retcode:?}"),
    }
    Ok(0)
}

/// Official `setTeamSGV` and `setAvatarSGV` of the run's cards and curses.
fn set_run_values(world: &mut World, scene: Entity, uid: Uid, values: &RoguelikeValues) {
    if let Some(team) = team_entity(world, scene, uid) {
        for (key, value) in &values.team {
            match *value {
                TeamValue::Set(value) => set_server_global_value(world, team, key, value),
                TeamValue::Add(delta) => add_server_global_value(world, team, key, delta).is_some(),
            };
        }
    }
    for (guid, key, value) in &values.avatars {
        let Some(avatar) = world.resource::<GuidIndex>().get(*guid) else {
            continue;
        };
        set_server_global_value(world, avatar, key, *value);
    }
}

/// Official only sends `DisableRoguelikeTrapNotify` with the key's card, which has no command.
fn disable_trap(cx: &mut ScriptCx, (sgv_key, _uid): (String, Value)) -> Result<i64, ScriptError> {
    if owner_found(opening_roguelike(cx))? {
        let data = cx.world.resource::<GameData>().0.clone();
        let card_id = data.activity().roguelike.card_of_sgv(&sgv_key);
        debug!("roguelike trap of card {card_id} disabled by {sgv_key}, not sent: no command");
    }
    Ok(0)
}

fn diary_round_and_room(cx: &mut ScriptCx, (): ()) -> Result<Vec<u32>, ScriptError> {
    opening_diary(cx)?;
    let owner = diary_owner(cx)?;
    let (round, room) = round_and_room(cx.world, owner).ok_or_else(diary_not_running)?;
    Ok(vec![round, room])
}

/// Official reads the stage without a running check: the progress's, else 0.
fn diary_stage(cx: &mut ScriptCx, (): ()) -> Result<OrZero, ScriptError> {
    opening_diary(cx)?;
    let owner = diary_owner(cx)?;
    Ok(OrZero(i64::from(progress_stage(cx.world, owner))))
}

/// Official `finishSingleRoom` on the frame's group; any refusal is -1.
fn finish_diary_room(cx: &mut ScriptCx, is_fail: bool) -> Result<i64, ScriptError> {
    opening_diary(cx)?;
    let owner = diary_owner(cx)?;
    let group_id = cx.frame.group_id.0;
    finish_room(cx.world, owner, group_id, is_fail).map_err(|_| diary_not_running())?;
    Ok(0)
}

fn diary_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    owner.ok_or(ScriptError::NoPlayer(uid))
}

/// Official's lookups in order: a run's level, its owner (`None` without), the opening activity.
fn level_owner(cx: &ScriptCx) -> Result<Option<Entity>, ScriptError> {
    in_dungeon(cx)?;
    let context = cx.world.get::<ActivityDungeon>(cx.frame.scene);
    if !matches!(context, Some(ActivityDungeon::Roguelike(_))) {
        return Err(refused("not a roguelike level"));
    }
    if !owner_found(opening(cx, NewActivityType::RoguelikeDungeon))? {
        return Ok(None);
    }

    scene_owner(cx).map(Some)
}

fn scene_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    owner.ok_or(ScriptError::NoPlayer(uid))
}

fn no_such_cell() -> ScriptError {
    refused("no roguelike room of the running level holds that group")
}

/// Official's lookups in order: a dungeon scene, its owner, the owner's opening roguelike dungeon.
fn opening_roguelike(cx: &ScriptCx) -> Result<(), ScriptError> {
    in_dungeon(cx)?;
    opening(cx, NewActivityType::RoguelikeDungeon)
}

/// Official's lookups in order: the frame's group, the owner, the owner's opening rogue diary.
fn opening_diary(cx: &ScriptCx) -> Result<(), ScriptError> {
    cx.group()?;
    opening(cx, NewActivityType::RogueDiary)
}

/// The owner is official `Scene::getOwnPlayer`, the frame's owner in the world.
fn opening(cx: &ScriptCx, activity_type: NewActivityType) -> Result<(), ScriptError> {
    let uid = cx.frame.owner_uid;
    let owner = cx.world.resource::<PlayerIndex>().get(uid);
    let owner = owner.ok_or(ScriptError::NoPlayer(uid))?;
    match opening_of_type(cx.world, owner, activity_type) {
        Some(_) => Ok(()),
        None => Err(refused("no such activity is opening for the scene owner")),
    }
}

/// `Ok(false)` without the scene owner, which official answers with 0 instead of -1.
fn owner_found(lookup: Result<(), ScriptError>) -> Result<bool, ScriptError> {
    match lookup {
        Ok(()) => Ok(true),
        Err(ScriptError::NoPlayer(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

fn in_dungeon(cx: &ScriptCx) -> Result<(), ScriptError> {
    match cx.world.get::<DungeonScene>(cx.frame.scene) {
        Some(_) => Ok(()),
        None => Err(refused("not a dungeon scene")),
    }
}

fn diary_not_running() -> ScriptError {
    refused("the rogue diary runtime is not running this room")
}

fn refused(message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "context",
        message: message.into(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::{PlayerIndex, PlayerUid};

    use crate::testing::{Harness, OTHER_DUNGEON, OWNER, ROGUE_DIARY, ROGUELIKE};

    /// `activity` open and group 7's scene a dungeon.
    fn in_dungeon(activity: u32, call: &str) -> Harness {
        let mut harness = Harness::new(call);
        harness.open(activity);
        harness.put_dungeon(OTHER_DUNGEON);
        harness
    }

    const CELL_CALLS: &str = "Record(context, ScriptLib.EnterRogueCell(context, 7))
         Record(context, ScriptLib.GetRogueCellState(context, 7))
         Record(context, ScriptLib.SetRogueCellState(context, 7, 2))
         Record(context, ScriptLib.EnterRogueDungeonNextLevel(context))";

    #[test]
    fn the_rogue_cell_calls_answer_officials_failure_in_any_dungeon() {
        let mut harness = in_dungeon(ROGUELIKE, CELL_CALLS);
        assert_eq!(harness.call(), ["-1", "0", "-1", "-1"]);

        let mut outside = Harness::new(CELL_CALLS);
        outside.open(ROGUELIKE);
        assert_eq!(outside.call(), ["-1", "0", "-1", "-1"]);
    }

    /// A roguelike level of `OTHER_DUNGEON` with no run behind it.
    fn in_level(call: &str) -> Harness {
        use open_shen_feature_activity::ActivityDungeon;
        use open_shen_feature_activity::roguelike_run::RoguelikeRun;

        let mut harness = in_dungeon(ROGUELIKE, call);
        let run = RoguelikeRun {
            stage_id: 1,
            level: 1,
            weight_id: 1,
            dungeon_id: OTHER_DUNGEON,
            onstage: Vec::new(),
            backstage: Vec::new(),
        };
        harness.put_context(ActivityDungeon::Roguelike(run));
        harness
    }

    #[test]
    fn the_rogue_cell_calls_find_no_room_in_a_level_without_a_run() {
        let calls = "Record(context, ScriptLib.EnterRogueCell(context, 7))
             Record(context, ScriptLib.GetRogueCellState(context, 7))
             Record(context, ScriptLib.SetRogueCellState(context, 7, 2))
             Record(context, ScriptLib.IsRogueBossCellPrevCellFinish(context))";
        let mut harness = in_level(calls);

        assert_eq!(harness.call(), ["-1", "0", "-1", "false"]);
    }

    #[test]
    fn entering_and_setting_a_rogue_cell_answer_0_without_the_scene_owner() {
        let calls = "Record(context, ScriptLib.EnterRogueCell(context, 7))
             Record(context, ScriptLib.GetRogueCellState(context, 7))
             Record(context, ScriptLib.SetRogueCellState(context, 7, 2))";
        let mut harness = in_level(calls);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["0", "0", "0"]);
    }

    #[test]
    fn card_gacha_is_minus_one_with_the_activity_and_without_the_frames_group() {
        let call = "Record(context, ScriptLib.DoRoguelikeCardGachaByLua(context, 1))";
        let mut harness = in_dungeon(ROGUELIKE, call);

        assert_eq!(harness.call(), ["-1"]);
        assert_eq!(harness.call_without_group(), ["-1"]);
    }

    const CURSE_AND_TRAP: &str = "Record(context, ScriptLib.TriggerRoguelikeCurseByLua(context, 1))
         Record(context, ScriptLib.DisableRoguelikeTrapBySgv(context, \"SGV_ROGUE_TRAPBLOCK\", 1))";

    #[test]
    fn the_curse_answers_0_whatever_the_activity_answers_as_the_trap_does() {
        let mut harness = in_dungeon(ROGUELIKE, CURSE_AND_TRAP);

        assert_eq!(harness.call(), ["0", "0"]);
    }

    #[test]
    fn curse_and_trap_are_minus_one_outside_a_dungeon_or_without_the_activity() {
        let mut outside = Harness::new(CURSE_AND_TRAP);
        outside.open(ROGUELIKE);
        assert_eq!(outside.call(), ["-1", "-1"]);

        let mut closed = in_dungeon(ROGUE_DIARY, CURSE_AND_TRAP);
        assert_eq!(closed.call(), ["-1", "-1"]);
    }

    #[test]
    fn curse_trap_and_gacha_answer_0_without_the_scene_owner_where_the_rest_fail() {
        let calls = format!(
            "{CURSE_AND_TRAP}
             Record(context, ScriptLib.DoRoguelikeCardGachaByLua(context, 1))
             Record(context, ScriptLib.IsRogueBossCellPrevCellFinish(context))
             Record(context, ScriptLib.FinishRogueDiaryDungeonSingleRoom(context, false))"
        );
        let mut harness = in_dungeon(ROGUELIKE, &calls);
        let owner = harness.world.resource::<PlayerIndex>().get(OWNER).unwrap();
        harness.world.entity_mut(owner).remove::<PlayerUid>();

        assert_eq!(harness.call(), ["0", "0", "0", "false", "-1"]);
    }

    #[test]
    fn the_rogue_diary_calls_answer_the_not_running_values() {
        let calls = "Record(context, #ScriptLib.GetRogueDiaryRoundAndRoom(context))
             Record(context, ScriptLib.GetRogueDiaryDungeonStage(context))
             Record(context, ScriptLib.FinishRogueDiaryDungeonSingleRoom(context, false))";
        let mut harness = in_dungeon(ROGUE_DIARY, calls);

        assert_eq!(harness.call(), ["0", "0", "-1"]);
    }

    #[test]
    fn enter_rogue_dungeon_next_level_settles_a_runs_level_won_once() {
        use open_shen_feature_activity::ActivityDungeon;
        use open_shen_feature_activity::roguelike_run::RoguelikeRun;
        use open_shen_world_dungeon::{DungeonOutcome, DungeonPhase, DungeonScene};

        let call = "Record(context, ScriptLib.EnterRogueDungeonNextLevel(context))";
        let mut harness = in_dungeon(ROGUELIKE, call);
        let run = RoguelikeRun {
            stage_id: 1,
            level: 1,
            weight_id: 1,
            dungeon_id: OTHER_DUNGEON,
            onstage: Vec::new(),
            backstage: Vec::new(),
        };
        harness.put_context(ActivityDungeon::Roguelike(run));

        assert_eq!(harness.call(), ["0"]);
        let phase = harness
            .world
            .get::<DungeonScene>(harness.scene)
            .unwrap()
            .phase;
        assert_eq!(phase, DungeonPhase::Settled(DungeonOutcome::Success));
        assert_eq!(harness.call(), ["-1"]);
    }
}
