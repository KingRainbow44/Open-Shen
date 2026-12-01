use open_shen_ecs::prelude::*;
use open_shen_feature_activity::mist_trial::{level, opening_schedule};
use open_shen_lua::mlua::{self, Lua, Table, Value};
use open_shen_proto::game::{MistTrialDunegonFailNotify, MistTrialFloorLevelNotify};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{DungeonId, Uid};
use open_shen_world_ability::values::set_server_global_value;
use open_shen_world_dungeon::DungeonScene;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::players_in_scene;
use open_shen_world_scene::team::entities::TeamEntity;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "FailMistTrialDungeonChallenge",
        fail_dungeon_challenge,
    )?;
    bind(lua, lib, "SetMistTrialServerGlobalValue", set_floor_level)
}

/// Official never reads `challenge_index`; 0 even when no player has the activity open.
fn fail_dungeon_challenge(cx: &mut ScriptCx, _challenge_index: Value) -> Result<i64, ScriptError> {
    let dungeon = dungeon_of(cx)?;
    if cx.frame.group.is_none() {
        return Err(refused("context", "no group"));
    }

    let world: &World = cx.world;
    let index = world.resource::<PlayerIndex>();
    let has_mist_trial = |uid: &Uid| {
        index
            .get(*uid)
            .is_some_and(|player| opening_schedule(world, player).is_some())
    };
    let uids: Vec<Uid> = players_in_scene(world, cx.frame.scene)
        .into_iter()
        .filter(has_mist_trial)
        .collect();
    if !uids.is_empty() {
        let notify = MistTrialDunegonFailNotify {
            dungeon_id: dungeon.0 as i32,
            ..MistTrialDunegonFailNotify::default()
        };
        send(cx.world, Recipient::Players(uids), notify);
    }

    Ok(0)
}

fn set_floor_level(cx: &mut ScriptCx, floor_level: u32) -> Result<i64, ScriptError> {
    let dungeon = dungeon_of(cx)?;
    let uid = cx.frame.owner_uid;
    let owner = cx
        .world
        .resource::<PlayerIndex>()
        .get(uid)
        .ok_or(ScriptError::NoPlayer(uid))?;
    let schedule = opening_schedule(cx.world, owner)
        .ok_or_else(|| refused("context", "the owner has no opening mist trial"))?;
    let data = cx.world.resource::<GameData>().0.clone();
    let row = level(&data, schedule, dungeon)
        .ok_or_else(|| refused("context", "no mist trial level for this dungeon"))?;
    let team = team_entity(cx.world, cx.frame.scene, uid)
        .ok_or_else(|| refused("context", "the owner has no team entity here"))?;
    let key = &row.server_global_value_key;
    if !set_server_global_value(cx.world, team, key, floor_level as f32) {
        return Err(refused(
            "floor_level",
            "the level row's key is not an SGV_ key",
        ));
    }

    let notify = MistTrialFloorLevelNotify {
        dungeon_scene_id: row.dungeon_id.0,
        floor_level,
        ..MistTrialFloorLevelNotify::default()
    };
    send(cx.world, Recipient::Player(uid), notify);

    Ok(0)
}

/// Official `dynamic_pointer_cast<DungeonScene>` on the context's scene.
fn dungeon_of(cx: &ScriptCx) -> Result<DungeonId, ScriptError> {
    cx.world
        .get::<DungeonScene>(cx.frame.scene)
        .map(|instance| instance.def.id)
        .ok_or_else(|| refused("context", "not a dungeon scene"))
}

pub(crate) fn team_entity(world: &World, scene: Entity, uid: Uid) -> Option<Entity> {
    let mut teams = world.try_query::<(Entity, &TeamEntity, &InScene)>()?;
    teams
        .iter(world)
        .find(|(_, team, held)| team.owner == uid && held.scene == scene)
        .map(|(team, _, _)| team)
}

fn refused(name: &'static str, message: &str) -> ScriptError {
    ScriptError::BadArgument {
        name,
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::game::{MistTrialDunegonFailNotify, MistTrialFloorLevelNotify};
    use open_shen_resources::key_hash;
    use open_shen_world_ability::ServerGlobalValues;

    use crate::testing::{Harness, MIST_DUNGEON, MIST_KEY, MIST_TRIAL, OTHER_DUNGEON};

    const FAIL: &str = "Record(context, ScriptLib.FailMistTrialDungeonChallenge(context, 999))";
    const SET: &str = "Record(context, ScriptLib.SetMistTrialServerGlobalValue(context, 3))";

    fn floor_level(harness: &Harness, team: bevy_ecs::entity::Entity) -> Option<f32> {
        let values = harness.world.get::<ServerGlobalValues>(team)?;
        values.get(key_hash(MIST_KEY))
    }

    #[test]
    fn fail_mist_trial_dungeon_challenge_tells_the_players_with_an_opening_mist_trial() {
        let mut harness = Harness::new(FAIL);
        harness.put_dungeon(MIST_DUNGEON);
        harness.enter_owner();
        assert_eq!(harness.call(), ["0"]);
        assert!(harness.sent_of::<MistTrialDunegonFailNotify>().is_empty());

        harness.open(MIST_TRIAL);
        assert_eq!(harness.call(), ["0"]);
        let notify = MistTrialDunegonFailNotify {
            dungeon_id: 7100,
            ..MistTrialDunegonFailNotify::default()
        };
        assert_eq!(harness.sent_of::<MistTrialDunegonFailNotify>(), [notify]);
    }

    #[test]
    fn fail_mist_trial_dungeon_challenge_is_minus_one_off_a_dungeon() {
        let mut harness = Harness::new(FAIL);
        harness.open(MIST_TRIAL);
        harness.enter_owner();

        assert_eq!(harness.call(), ["-1"]);
        assert!(harness.sent_of::<MistTrialDunegonFailNotify>().is_empty());
    }

    #[test]
    fn set_mist_trial_server_global_value_writes_the_rows_key_on_the_owners_team() {
        let mut harness = Harness::new(SET);
        harness.open(MIST_TRIAL);
        harness.put_dungeon(MIST_DUNGEON);
        let team = harness.enter_owner();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(floor_level(&harness, team), Some(3.0));
        let notify = MistTrialFloorLevelNotify {
            dungeon_scene_id: 7100,
            floor_level: 3,
            ..MistTrialFloorLevelNotify::default()
        };
        assert_eq!(harness.sent_of::<MistTrialFloorLevelNotify>(), [notify]);
    }

    #[test]
    fn set_mist_trial_server_global_value_is_minus_one_without_the_activity_or_the_row() {
        let mut harness = Harness::new(SET);
        let team = harness.enter_owner();
        assert_eq!(harness.call(), ["-1"]);

        harness.put_dungeon(MIST_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);

        harness.open(MIST_TRIAL);
        harness.put_dungeon(OTHER_DUNGEON);
        assert_eq!(harness.call(), ["-1"]);

        assert_eq!(floor_level(&harness, team), None);
        assert!(harness.sent_of::<MistTrialFloorLevelNotify>().is_empty());
    }
}
