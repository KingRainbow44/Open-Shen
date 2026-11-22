use open_shen_ecs::prelude::*;
use open_shen_lua::ScriptEvent;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_player_quest::event::ItemGivingFinished;
use open_shen_player_quest::giving::activate_gadget;
use open_shen_player_quest::{lua_notify, state};
use open_shen_script::{OrZero, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, QuestId, Uid};
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_dungeon::def::Involve;
use open_shen_world_group::consts::EventType;
use open_shen_world_group::event::{GroupEvent, GroupTarget, raise};
use open_shen_world_group::find_group;
use open_shen_world_group::load::block_group_script;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::kind::SceneKind;
use open_shen_world_scene::scene::SceneRoot;
use tracing::warn;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(lua, lib, "GetQuestState", get_quest_state)?;
    bind(lua, lib, "GetQuestStateByUid", get_quest_state_by_uid)?;
    bind(lua, lib, "GetHostQuestState", get_host_quest_state)?;
    bind(lua, lib, "AddQuestProgress", add_quest_progress)?;
    bind(lua, lib, "FinishRandTask", finish_rand_task)?;
    bind(
        lua,
        lib,
        "ActiveGadgetItemGiving",
        active_gadget_item_giving,
    )
}

/// Official `Scene::findEntity<Avatar>`; anything missing is `QUEST_STATE_NONE`, not -1.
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

/// Official `Scene::findPlayer`: only a player standing in the frame's scene.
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

/// Official `isPlayerScene`, or a dungeon whose involve type is `INVOLVE_ONLY_SINGLE`.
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

/// Official checks the owner before the key; guests in the scene get nothing.
fn add_quest_progress(cx: &mut ScriptCx, key: String) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    if key.is_empty() {
        return Err(ScriptError::BadArgument {
            name: "quest_param",
            message: "empty".into(),
        });
    }

    lua_notify(cx.world, owner, &key);

    Ok(0)
}

/// Official's group and world scene checks; no group is a rand task's while none spawns.
fn finish_rand_task(
    cx: &mut ScriptCx,
    (_rand_task_id, _is_succ): (u32, bool),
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

    Ok(0)
}

/// Official: the scene owner's giving, for a gadget some block group script lists.
fn active_gadget_item_giving(
    cx: &mut ScriptCx,
    (giving_id, group_id, config_id): (u32, u32, u32),
) -> Result<i64, ScriptError> {
    let owner = scene_owner(cx)?;
    let scripted = block_group_script(cx.world, GroupId(group_id)).is_some_and(|script| {
        let config = ConfigId(config_id);
        script
            .gadgets
            .iter()
            .any(|gadget| gadget.config_id == config)
    });
    if !scripted {
        return Err(ScriptError::NoEntity {
            group_id: GroupId(group_id),
            config_id: ConfigId(config_id),
        });
    }

    let active = activate_gadget(cx.world, owner, giving_id, group_id, config_id);
    Ok(if active.is_ok() { 0 } else { -1 })
}

/// Official `Scene::getOwnPlayer`.
fn scene_owner(cx: &ScriptCx) -> Result<Entity, ScriptError> {
    let uid = cx.frame.owner_uid;
    cx.world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))
}

/// Official `onItemGivingReq`: a gadget hand-in fires its group in the player's current scene.
pub(crate) fn on_item_giving_finished(world: &mut World, finished: &ItemGivingFinished) {
    let Some(gadget) = finished.gadget else {
        return;
    };
    let player = world.resource::<PlayerIndex>().get(finished.uid);
    let Some(presence) = player.and_then(|player| world.get::<ScenePresence>(player)) else {
        return;
    };
    let Some(group) = find_group(world, presence.scene, GroupId(gadget.group_id)) else {
        warn!(
            "gadget giving {} finished, but group {} is not in the scene",
            finished.giving_id, gadget.group_id
        );
        return;
    };

    let evt = ScriptEvent {
        param1: gadget.config_id.into(),
        param2: finished.giving_id.into(),
        uid: Some(finished.uid),
        ..ScriptEvent::default()
    };
    let target = GroupTarget::Group(group);
    raise(
        world,
        GroupEvent::new(EventType::GadgetGivingFinished, target, evt),
    );
}

fn quest_state(cx: &ScriptCx, player: Entity, quest_id: u32) -> i64 {
    state(cx.world, player, QuestId(quest_id)).code().into()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use open_shen_ecs::prelude::{GameData, Outbox};
    use open_shen_lua::ScriptEvent;
    use open_shen_player_quest::event::ItemGivingFinished;
    use open_shen_player_quest::giving::GadgetGiving;
    use open_shen_player_quest::state::QuestState;
    use open_shen_proto::game::GivingRecordChangeNotify;
    use open_shen_resources::{DungeonRow, DungeonTables, ResourcePack, Table};
    use open_shen_types::{DungeonId, EntityCategory};
    use open_shen_world_dungeon::{DungeonDef, DungeonScene};
    use open_shen_world_group::consts::QUEST_STATE;
    use open_shen_world_scene::kind::SceneKind;

    use crate::testing::{GIVING, GUEST, Harness, OWNER};

    const SINGLE: DungeonId = DungeonId(1);
    const MULTIPLE: DungeonId = DungeonId(2);

    #[test]
    fn a_gadget_giving_needs_a_scripted_gadget_and_a_restartable_giving() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.ActiveGadgetItemGiving(context, {GIVING}, 7, 5))\n\
             Record(context, ScriptLib.ActiveGadgetItemGiving(context, {GIVING}, 7, 6))\n\
             Record(context, ScriptLib.ActiveGadgetItemGiving(context, {GIVING}, 8, 5))\n\
             Record(context, ScriptLib.ActiveGadgetItemGiving(context, 4242, 7, 5))"
        ));

        harness.world.resource_mut::<Outbox>().take();
        assert_eq!(harness.call(), ["0", "-1", "-1", "-1"]);
        let sent: Vec<GivingRecordChangeNotify> = harness
            .world
            .resource_mut::<Outbox>()
            .take()
            .into_iter()
            .filter_map(|sent| GivingRecordChangeNotify::try_from(sent.packet).ok())
            .collect();
        let [notify] = &sent[..] else {
            panic!("one giving notify, got {sent:?}");
        };
        let record = notify.giving_record.clone().unwrap();
        let told = (record.giving_id, record.group_id, record.config_id);
        assert_eq!(told, (GIVING, 7, 5));
    }

    #[test]
    fn a_gadget_hand_in_raises_gadget_giving_finished_on_its_group_in_the_players_scene() {
        let mut harness = Harness::new("");
        let gadget = GadgetGiving {
            group_id: 7,
            config_id: 5,
        };
        let finished = |gadget| ItemGivingFinished {
            uid: OWNER,
            giving_id: GIVING,
            gadget,
        };
        let elsewhere = harness.other_scene();
        harness.enter(OWNER, elsewhere);
        assert!(harness.finish_giving(finished(Some(gadget))).is_empty());

        let scene = harness.scene();
        harness.enter(OWNER, scene);
        assert!(harness.finish_giving(finished(None)).is_empty());
        let recorded = harness.finish_giving(finished(Some(gadget)));

        assert_eq!(recorded, [format!("5 {GIVING} 1")]);
    }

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
        let on = |target| ScriptEvent {
            target_eid: Some(target),
            ..ScriptEvent::default()
        };

        assert_ne!(away, avatar);
        assert_eq!(harness.call(), ["0", "0"]);
        assert_eq!(harness.call_with(on(weapon)), ["0", "0"]);
        assert_eq!(harness.call_with(on(away)), ["0", "0"]);
        assert_eq!(harness.call_with(on(avatar)), ["2", "0"]);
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
        let by_guest = ScriptEvent {
            uid: Some(GUEST),
            ..ScriptEvent::default()
        };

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
}
