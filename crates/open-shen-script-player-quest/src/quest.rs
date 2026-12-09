use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_quest::random::task::RandTaskHooks;
use open_shen_player_quest::state::QuestState;
use open_shen_player_quest::{lua_notify, state};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{EntityCategory, EntityId, QuestId, TalkId, Uid};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_dungeon::def::Involve;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetQuestState", get_quest_state)?;
    bind(lua, lib, "GetQuestStateByUid", get_quest_state_by_uid)?;
    bind(lua, lib, "GetHostQuestState", get_host_quest_state)?;
    bind(lua, lib, "AddQuestProgress", add_quest_progress)?;
    bind(lua, lib, "FinishRandTask", finish_rand_task)
}

/// Anything missing is `QUEST_STATE_NONE`, not -1.
fn get_quest_state(
    cx: &mut ScriptCx,
    (entity_id, quest_id): (u32, u32),
) -> Result<OrZero, ScriptError> {
    let id = EntityId::from_raw(entity_id);
    let player = cx
        .scene_entity(id)
        .filter(|_| id.category() == Some(EntityCategory::Avatar))
        .and_then(|avatar| owner_of(cx.world, avatar))
        .map(|(player, _)| player)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "entity_id",
            message: format!("no avatar {entity_id} in this scene"),
        })?;

    Ok(OrZero(quest_state(cx, player, quest_id)))
}

/// The quest state of a player standing in the frame's scene.
fn get_quest_state_by_uid(
    cx: &mut ScriptCx,
    (uid, quest_id): (u32, u32),
) -> Result<i64, ScriptError> {
    let uid = Uid(uid);
    let player = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .filter(|&player| {
            cx.world
                .get::<ScenePresence>(player)
                .is_some_and(|presence| presence.scene == cx.frame.scene)
        })
        .ok_or(ScriptError::NoPlayer(uid))?;

    Ok(quest_state(cx, player, quest_id))
}

/// The owner's quest state in a player scene, or a dungeon of involve type `INVOLVE_ONLY_SINGLE`.
fn get_host_quest_state(cx: &mut ScriptCx, quest_id: u32) -> Result<i64, ScriptError> {
    let kind = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.kind);
    let single_dungeon = cx
        .world
        .get::<DungeonScene>(cx.frame.scene)
        .is_some_and(|dungeon| dungeon.def.involve == Involve::OnlySingle);
    if !single_dungeon && !matches!(kind, Some(SceneKind::BigWorld | SceneKind::Room)) {
        return Err(ScriptError::BadArgument {
            name: "context",
            message: format!("{kind:?} is not a player scene"),
        });
    }

    let owner = scene_owner(cx)?;

    Ok(quest_state(cx, owner, quest_id))
}

/// The owner is checked before the key.
///
/// Guests in the scene get nothing.
fn add_quest_progress(cx: &mut ScriptCx, key: String) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    if key.is_empty() {
        return Err(ScriptError::BadArgument { name: "quest_param", message: "empty".into() });
    }

    lua_notify(cx.world, owner, &key);

    Ok(0)
}

/// The group and world scene checks, then the encounter's finish, 0 for another group.
fn finish_rand_task(
    cx: &mut ScriptCx,
    (rand_task_id, is_succ): (u32, bool),
) -> Result<i64, ScriptError> {
    cx.group()?;
    let kind = cx
        .world
        .get::<SceneRoot>(cx.frame.scene)
        .map(|root| root.kind);
    if kind != Some(SceneKind::BigWorld) {
        return Err(ScriptError::BadArgument {
            name: "context",
            message: format!("{kind:?} is not a world scene"),
        });
    }

    let Some(finish) = cx
        .world
        .get_resource::<RandTaskHooks>()
        .and_then(|hooks| hooks.finish)
    else {
        return Ok(0);
    };

    let (scene, group_id) = (cx.frame.scene, cx.frame.group_id);

    Ok(finish(cx.world, scene, group_id, rand_task_id, is_succ).unwrap_or(0))
}

/// The player who owns the scene the script runs in.
pub(crate) fn scene_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
}

fn quest_state(cx: &ScriptCx, player: Entity, quest_id: u32) -> i64 {
    state(cx.world, player, QuestId(quest_id)).code().into()
}

/// Is `quest` running for the player, with `talk` 0 or one of its parent's talks?
pub(crate) fn runs_quest_talk(world: &World, player: Entity, quest: QuestId, talk: TalkId) -> bool {
    if state(world, player, quest) != QuestState::Unfinished {
        return false;
    }
    let tables = world.resource::<GameData>().0.quest();
    let main = tables.subs.get(quest).map(|row| row.main);

    talk.0 == 0
        || tables
            .talk
            .talks
            .get(talk)
            .is_some_and(|row| Some(row.quest_id) == main)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{Entity, GameData, World};
    use open_shen_lua::ScriptEvent;
    use open_shen_player_quest::random::task::RandTaskHooks;
    use open_shen_player_quest::state::QuestState;
    use open_shen_resources::{DungeonRow, DungeonTables, ResourcePack, Table};
    use open_shen_types::{DungeonId, EntityCategory, GroupId, TalkId};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene};
    use open_shen_world_group::consts::QUEST_STATE;
    use open_shen_world_scene::kind::SceneKind;

    use super::runs_quest_talk;
    use crate::testing::{GUEST, Harness, OWNER, QUEST, TALK};

    const SINGLE: DungeonId = DungeonId(1);
    const MULTIPLE: DungeonId = DungeonId(2);

    /// One `INVOLVE_ONLY_SINGLE` dungeon and one `INVOLVE_SINGLE_MULTIPLE`.
    fn dungeon(id: DungeonId) -> DungeonScene {
        let row = |id, involve: &str| DungeonRow {
            id,
            involve_type: involve.to_owned(),
            ..DungeonRow::default()
        };

        let rows = vec![
            row(SINGLE, "INVOLVE_ONLY_SINGLE"),
            row(MULTIPLE, "INVOLVE_SINGLE_MULTIPLE"),
        ];
        let mut pack = ResourcePack::for_tests("7.2.0");
        pack.set_dungeon(DungeonTables {
            dungeons: Table::from_rows("DungeonExcelConfigData.json", rows).unwrap(),
            ..DungeonTables::default()
        });

        let def = DungeonDef::resolve(&GameData(Arc::new(pack)), id).unwrap();

        DungeonScene::new(def, OWNER, None)
    }

    const STATES: &str = "\
Record(context, ScriptLib.GetQuestState(context, evt.target_eid, 90101))
Record(context, ScriptLib.GetQuestState(context, evt.target_eid, 4242))";

    #[test]
    fn the_quest_state_table_holds_player_quest_codes() {
        let states = [
            ("NONE", QuestState::None),
            ("UNSTARTED", QuestState::Unstarted),
            ("UNFINISHED", QuestState::Unfinished),
            ("FINISHED", QuestState::Finished),
            ("FAILED", QuestState::Failed),
        ];
        assert_eq!(QUEST_STATE.members.len(), states.len());

        for (name, state) in states {
            let member = QUEST_STATE
                .members
                .iter()
                .find(|(member, _)| *member == name);
            assert_eq!(member.map(|(_, code)| *code), Some(state as i64), "{name}");
        }
    }

    #[test]
    fn get_quest_state_reads_the_avatar_player_and_0_without_one_in_the_scene() {
        let mut harness = Harness::new(STATES);
        harness.accept(OWNER);
        let scene = harness.scene();
        let elsewhere = harness.other_scene();
        let weapon = harness.owned(OWNER, EntityCategory::Weapon, scene);
        let avatar = harness.owned(OWNER, EntityCategory::Avatar, scene);
        let away = harness.owned(OWNER, EntityCategory::Avatar, elsewhere);
        let on = |target| ScriptEvent { target_eid: Some(target), ..ScriptEvent::default() };

        assert_ne!(away, avatar);
        assert_eq!(harness.call(), ["0", "0"]);
        assert_eq!(harness.call_with(on(weapon)), ["0", "0"]);
        assert_eq!(harness.call_with(on(away)), ["0", "0"]);
        assert_eq!(harness.call_with(on(avatar)), ["2", "0"]);
    }

    #[test]
    fn get_quest_state_reads_entity_0_as_no_avatar_not_the_context_player() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.GetQuestState(context, 0, 90101))");
        harness.accept(OWNER);
        let scene = harness.scene();
        harness.owned(OWNER, EntityCategory::Avatar, scene);

        assert_eq!(harness.call(), ["0"]);
    }

    #[test]
    fn get_quest_state_by_uid_needs_the_player_in_the_frame_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetQuestStateByUid(context, 1, 90101))\n\
             Record(context, ScriptLib.GetQuestStateByUid(context, 1, 4242))\n\
             Record(context, ScriptLib.GetQuestStateByUid(context, 2, 90101))",
        );
        harness.accept(OWNER);
        assert_eq!(harness.call(), ["-1", "-1", "-1"]);

        let elsewhere = harness.other_scene();
        harness.enter(OWNER, elsewhere);
        assert_eq!(harness.call(), ["-1", "-1", "-1"]);

        let scene = harness.scene();
        harness.enter(OWNER, scene);
        assert_eq!(harness.call(), ["2", "0", "-1"]);
    }

    #[test]
    fn get_host_quest_state_reads_the_owner_in_a_player_scene_or_a_single_player_dungeon() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetHostQuestState(context, 90101))\n\
             Record(context, ScriptLib.GetHostQuestState(context, 4242))",
        );
        harness.accept(OWNER);
        assert_eq!(harness.call(), ["2", "0"]);

        harness.set_scene_kind(SceneKind::Room);
        assert_eq!(harness.call(), ["2", "0"]);

        for refused in [
            SceneKind::Dungeon,
            SceneKind::HomeWorld,
            SceneKind::HomeRoom,
        ] {
            harness.set_scene_kind(refused);
            assert_eq!(harness.call(), ["-1", "-1"], "{refused:?}");
        }

        harness.set_scene_kind(SceneKind::Dungeon);
        let scene = harness.scene();
        harness.world.entity_mut(scene).insert(dungeon(MULTIPLE));
        assert_eq!(harness.call(), ["-1", "-1"]);

        harness.world.entity_mut(scene).insert(dungeon(SINGLE));
        assert_eq!(harness.call(), ["2", "0"]);
    }

    #[test]
    fn add_quest_progress_notifies_only_the_scene_owner() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.AddQuestProgress(context, 'Q90101'))");
        harness.add_guest();
        harness.accept(OWNER);
        harness.accept(GUEST);
        let by_guest = ScriptEvent { uid: Some(GUEST), ..ScriptEvent::default() };

        assert_eq!(harness.call_with(by_guest), ["0"]);
        assert_eq!(harness.state(OWNER), QuestState::Finished);
        assert_eq!(harness.state(GUEST), QuestState::Unfinished);
    }

    #[test]
    fn finish_rand_task_answers_0_in_the_big_world_and_minus_one_elsewhere() {
        let mut harness =
            Harness::new("Record(context, ScriptLib.FinishRandTask(context, 1, true))");
        assert_eq!(harness.call(), ["0"]);

        for refused in [
            SceneKind::Room,
            SceneKind::Dungeon,
            SceneKind::HomeWorld,
            SceneKind::HomeRoom,
        ] {
            harness.set_scene_kind(refused);
            assert_eq!(harness.call(), ["-1"], "{refused:?}");
        }
    }

    fn finish_if_task_two(
        _: &mut World,
        _: Entity,
        _: GroupId,
        rand_task_id: u32,
        is_succ: bool,
    ) -> Option<i64> {
        (rand_task_id == 2).then_some(if is_succ { 7 } else { 8 })
    }

    #[test]
    fn finish_rand_task_hands_a_group_a_rand_task_created_to_the_encounter() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.FinishRandTask(context, 2, true))\n\
             Record(context, ScriptLib.FinishRandTask(context, 2, false))\n\
             Record(context, ScriptLib.FinishRandTask(context, 3, true))",
        );
        let hooks = RandTaskHooks { finish: Some(finish_if_task_two) };
        harness.world.insert_resource(hooks);

        assert_eq!(harness.call(), ["7", "8", "0"]);
    }

    #[test]
    fn add_quest_progress_with_an_empty_key_returns_minus_one() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AddQuestProgress(context, ''))\n\
             Record(context, ScriptLib.AddQuestProgress(context, 'Q9010'))",
        );
        harness.accept(OWNER);

        assert_eq!(harness.call(), ["-1", "0"]);
        assert_eq!(harness.state(OWNER), QuestState::Unfinished);
    }

    #[test]
    fn a_scene_tag_change_needs_the_quest_running_and_a_talk_of_its_parent() {
        let mut harness = Harness::new("");
        let player = harness.player(OWNER);
        let runs = |harness: &Harness, talk| runs_quest_talk(&harness.world, player, QUEST, talk);
        assert!(!runs(&harness, TalkId(0)));

        harness.accept(OWNER);

        assert!(runs(&harness, TalkId(0)));
        assert!(runs(&harness, TALK));
        assert!(!runs(&harness, TalkId(TALK.0 + 1)));
    }
}
