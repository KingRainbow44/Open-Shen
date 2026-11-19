use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityCategory, EntityId, Uid};
use open_shen_world_ability::{
    add_server_global_value, is_server_global_key, set_server_global_value,
};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::team::entities::TeamEntity;

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "SetEntityServerGlobalValueByConfigId",
        set_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "SetEntityServerGlobalValueByEntityId",
        set_by_entity_id,
    )?;
    bind(lua, lib, "SetTeamServerGlobalValue", set_team)?;
    bind(lua, lib, "AddTeamServerGlobalValue", add_team)
}

/// Official `Group::findEntityByConfigId<Creature>` in the own group: a monster or a gadget.
fn set_by_config_id(
    cx: &mut ScriptCx,
    (config_id, key, value): (u32, String, f32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let config_id = ConfigId(config_id);
    let creature = [MemberKind::Monster, MemberKind::Gadget]
        .into_iter()
        .find_map(|kind| member(cx.world, group, kind, config_id))
        .ok_or(ScriptError::NoEntity {
            group_id: cx.frame.group_id,
            config_id,
        })?;

    set(cx, creature, &key, value)
}

/// Official `Scene::findEntity<Creature>`: any creature of the frame's scene.
fn set_by_entity_id(
    cx: &mut ScriptCx,
    (entity_id, key, value): (u32, String, f32),
) -> Result<i64, ScriptError> {
    let id = EntityId::from_raw(entity_id);
    let creature = cx
        .scene_entity(id)
        .filter(|_| is_creature(id))
        .ok_or_else(|| ScriptError::BadArgument {
            name: "entity_id",
            message: format!("no creature {entity_id} in this scene"),
        })?;

    set(cx, creature, &key, value)
}

fn set_team(cx: &mut ScriptCx, (uid, key, value): (u32, String, f32)) -> Result<i64, ScriptError> {
    let team = team_entity(cx, Uid(uid))?;
    set(cx, team, &key, value)
}

fn add_team(cx: &mut ScriptCx, (uid, key, delta): (u32, String, f32)) -> Result<i64, ScriptError> {
    let team = team_entity(cx, Uid(uid))?;
    add_server_global_value(cx.world, team, &key, delta).ok_or_else(|| not_server_key(&key))?;
    Ok(0)
}

fn set(cx: &mut ScriptCx, creature: Entity, key: &str, value: f32) -> Result<i64, ScriptError> {
    if !is_server_global_key(key) {
        return Err(not_server_key(key));
    }
    set_server_global_value(cx.world, creature, key, value);
    Ok(0)
}

fn not_server_key(key: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "key",
        message: format!("{key:?} is not a server global value key"),
    }
}

/// Official's `Creature` subclasses; an NPC or a region holds no ability values.
fn is_creature(id: EntityId) -> bool {
    matches!(
        id.category(),
        Some(
            EntityCategory::Avatar
                | EntityCategory::Monster
                | EntityCategory::Gadget
                | EntityCategory::Team
                | EntityCategory::MpLevel
                | EntityCategory::PlayTeamEntity
                | EntityCategory::Scene
        )
    )
}

/// Official `Scene::findPlayer(uid)`, then that player's team entity.
fn team_entity(cx: &ScriptCx, uid: Uid) -> Result<Entity, ScriptError> {
    let world: &World = cx.world;
    let scene = cx.frame.scene;
    let in_scene = world
        .resource::<PlayerIndex>()
        .get(uid)
        .and_then(|player| world.get::<ScenePresence>(player))
        .is_some_and(|presence| presence.scene == scene);
    if !in_scene {
        return Err(ScriptError::NoPlayer(uid));
    }

    let mut teams = world
        .try_query::<(Entity, &TeamEntity, &InScene)>()
        .ok_or(ScriptError::NoPlayer(uid))?;
    teams
        .iter(world)
        .find(|(_, team, held)| team.owner == uid && held.scene == scene)
        .map(|(team, _, _)| team)
        .ok_or_else(|| ScriptError::BadArgument {
            name: "uid",
            message: format!("player {uid:?} has no team entity"),
        })
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_world_ability::{ServerGlobalValues, key_hash};
    use open_shen_world_group::group::MemberKind;

    use crate::testing::Harness;

    fn value(harness: &Harness, entity: Entity, key: &str) -> Option<f32> {
        harness
            .world
            .get::<ServerGlobalValues>(entity)
            .and_then(|values| values.get(key_hash(key)))
    }

    #[test]
    fn by_config_id_sets_a_monster_or_gadget_of_the_own_group_only() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetEntityServerGlobalValueByConfigId(context, 1, 'SGV_A', 2))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByConfigId(context, 2, 'SGV_A', 3))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByConfigId(context, 3, 'SGV_A', 4))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByConfigId(context, 9, 'SGV_A', 5))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByConfigId(context, 1, 'Charge', 6))",
        );
        assert_eq!(harness.call(), ["0", "0", "-1", "-1", "-1"]);

        let monster = harness.member(MemberKind::Monster, 1);
        let gadget = harness.member(MemberKind::Gadget, 2);
        let npc = harness.member(MemberKind::Npc, 3);
        assert_eq!(value(&harness, monster, "SGV_A"), Some(2.0));
        assert_eq!(value(&harness, monster, "Charge"), None);
        assert_eq!(value(&harness, gadget, "SGV_A"), Some(3.0));
        assert_eq!(value(&harness, npc, "SGV_A"), None);
    }

    #[test]
    fn by_entity_id_sets_a_creature_of_the_scene_but_not_an_npc() {
        let mut harness = Harness::new(
            "local monster = ScriptLib.GetEntityIdByConfigId(context, 1)\n\
             local npc = ScriptLib.GetEntityIdByConfigId(context, 3)\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, monster, 'SGV_B', 7))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, npc, 'SGV_B', 8))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, 0, 'SGV_B', 9))\n\
             Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, monster, 'B', 1))",
        );
        assert_eq!(harness.call(), ["0", "-1", "-1", "-1"]);

        let monster = harness.member(MemberKind::Monster, 1);
        let npc = harness.member(MemberKind::Npc, 3);
        assert_eq!(value(&harness, monster, "SGV_B"), Some(7.0));
        assert_eq!(value(&harness, npc, "SGV_B"), None);
    }

    #[test]
    fn team_values_land_on_the_named_player_team_entity_in_this_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetTeamServerGlobalValue(context, 1, 'SGV_T', 2))\n\
             Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', 3))\n\
             Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', -10))\n\
             Record(context, ScriptLib.SetTeamServerGlobalValue(context, 2, 'SGV_T', 1))\n\
             Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'Coin', 1))",
        );
        assert_eq!(harness.call(), ["-1", "-1", "-1", "-1", "-1"]);

        let team = harness.enter_owner();
        assert_eq!(harness.call(), ["0", "0", "0", "-1", "-1"]);
        assert_eq!(value(&harness, team, "SGV_T"), Some(0.0));
        assert_eq!(value(&harness, team, "Coin"), None);
    }

    #[test]
    fn adding_to_a_team_value_sums_the_held_value() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', 2))\n\
             Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', 3))",
        );
        let team = harness.enter_owner();

        assert_eq!(harness.call(), ["0", "0"]);
        assert_eq!(value(&harness, team, "SGV_T"), Some(5.0));
    }
}
