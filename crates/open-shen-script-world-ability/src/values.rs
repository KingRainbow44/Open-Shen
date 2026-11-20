use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, IntoLua, Lua, Table, Value};
use open_shen_script::{OrZero, Ret, ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, EntityCategory, EntityId, GroupId, Uid};
use open_shen_world_ability::{
    add_server_global_value, dynamic_value, key_hash, set_server_global_value,
};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_scene::enter::ScenePresence;
use open_shen_world_scene::entity::EntityKind;
use open_shen_world_scene::ids::InScene;
use open_shen_world_scene::scene::SceneRoot;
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
    bind(lua, lib, "AddTeamServerGlobalValue", add_team)?;
    bind(lua, lib, "GetTeamServerGlobalValue", get_team)?;
    bind(lua, lib, "GetTeamAbilityFloatValue", get_team)?;
    bind(lua, lib, "GetGadgetAbilityFloatValue", get_gadget)?;
    bind(lua, lib, "GetGadgetAbilityUIntValue", get_gadget_uint)?;
    bind(lua, lib, "GetTeamAbilityUIntValue", get_team_uint)?;
    bind(lua, lib, "GetMonsterAbilityFloatValue", get_monster)
}

/// Official's `float` getters report 0.0, not -1, when the call fails.
struct FloatOrZero(f32);

impl Ret for FloatOrZero {
    fn failure() -> Self {
        Self(0.0)
    }
}

impl IntoLua for FloatOrZero {
    fn into_lua(self, lua: &Lua) -> mlua::Result<Value> {
        self.0.into_lua(lua)
    }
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

fn set_by_entity_id(
    cx: &mut ScriptCx,
    (entity_id, key, value): (u32, String, f32),
) -> Result<i64, ScriptError> {
    let creature = scene_creature(cx, entity_id).ok_or_else(|| ScriptError::BadArgument {
        name: "entity_id",
        message: format!("no creature {entity_id} in this scene"),
    })?;

    set(cx, creature, &key, value)
}

/// Official `Scene::findEntity<Creature>`: any creature of the frame's scene, the scene too.
pub(crate) fn scene_creature(cx: &ScriptCx, entity_id: u32) -> Option<Entity> {
    let id = EntityId::from_raw(entity_id);
    cx.scene_entity(id).filter(|&entity| {
        cx.world.get::<SceneRoot>(entity).is_some() || is_creature(cx.world, entity)
    })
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

fn get_team(cx: &mut ScriptCx, (uid, key): (u32, String)) -> Result<FloatOrZero, ScriptError> {
    let team = team_entity(cx, Uid(uid))?;
    let value = dynamic_value(cx.world, team, key_hash(&key)).unwrap_or_default();
    Ok(FloatOrZero(value))
}

/// Config id 0 is the controller call's gadget; else group 0 is the own one, as official.
fn get_gadget(
    cx: &mut ScriptCx,
    (group_id, config_id, key): (u32, u32, String),
) -> Result<FloatOrZero, ScriptError> {
    let gadget = match config_id {
        0 => cx.context_gadget()?,
        _ => group_member(cx, group_id, MemberKind::Gadget, config_id)?,
    };
    Ok(ability_value(cx, gadget, &key))
}

/// Official reads a `UINT` typed dynamic value; 044 keeps floats only, so it casts (human pick).
fn get_gadget_uint(cx: &mut ScriptCx, args: (u32, u32, String)) -> Result<OrZero, ScriptError> {
    get_gadget(cx, args).map(as_uint)
}

fn get_team_uint(cx: &mut ScriptCx, args: (u32, String)) -> Result<OrZero, ScriptError> {
    get_team(cx, args).map(as_uint)
}

/// Saturating: a negative or NaN value reads 0, where C++'s cast would be undefined.
fn as_uint(value: FloatOrZero) -> OrZero {
    OrZero(i64::from(value.0 as u32))
}

/// As `get_gadget`, but no frame carries official's context monster, so config id 0 misses.
fn get_monster(
    cx: &mut ScriptCx,
    (group_id, config_id, key): (u32, u32, String),
) -> Result<FloatOrZero, ScriptError> {
    let monster = group_member(cx, group_id, MemberKind::Monster, config_id)?;
    Ok(ability_value(cx, monster, &key))
}

/// Official `ScriptLib::findEntityByConfigId`: group 0 is the own one, else `Scene::findGroup`.
fn group_member(
    cx: &mut ScriptCx,
    group_id: u32,
    kind: MemberKind,
    config_id: u32,
) -> Result<Entity, ScriptError> {
    let group_id = GroupId(group_id);
    let config_id = ConfigId(config_id);
    let group = cx.load_group_or_own(group_id)?;
    member(cx.world, group, kind, config_id).ok_or(ScriptError::NoEntity {
        group_id,
        config_id,
    })
}

/// Official `getDynamicValue<float>`, 0.0 for a key the entity does not hold.
fn ability_value(cx: &ScriptCx, entity: Entity, key: &str) -> FloatOrZero {
    FloatOrZero(dynamic_value(cx.world, entity, key_hash(key)).unwrap_or_default())
}

fn set(cx: &mut ScriptCx, creature: Entity, key: &str, value: f32) -> Result<i64, ScriptError> {
    if !set_server_global_value(cx.world, creature, key, value) {
        return Err(not_server_key(key));
    }
    Ok(0)
}

fn not_server_key(key: &str) -> ScriptError {
    ScriptError::BadArgument {
        name: "key",
        message: format!("{key:?} is not a server global value key"),
    }
}

/// Official's `Creature` subclasses, the scene aside; an NPC or a region holds no ability values.
fn is_creature(world: &World, entity: Entity) -> bool {
    matches!(
        world.get::<EntityKind>(entity).map(|kind| kind.0),
        Some(
            EntityCategory::Avatar
                | EntityCategory::Monster
                | EntityCategory::Gadget
                | EntityCategory::Team
                | EntityCategory::MpLevel
                | EntityCategory::PlayTeamEntity
        )
    )
}

/// Official `Scene::findPlayer(uid)`, then that player's team entity.
pub(crate) fn team_entity(cx: &ScriptCx, uid: Uid) -> Result<Entity, ScriptError> {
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
    use open_shen_world_ability::{ServerGlobalValues, key_hash, set_server_global_value};
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_scene::ids::SCENE_ENTITY_ID;

    use super::*;
    use crate::testing::Harness;

    /// A 7.2 arrow's id as the client sends it: category 4 under the client's top bit.
    const CLIENT_ARROW: u32 = 0xA030_0444;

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
    fn by_entity_id_sets_a_7_2_client_gadget() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, {CLIENT_ARROW}, 'SGV_C', 4))"
        ));
        let in_scene = InScene {
            scene: harness.scene(),
            id: EntityId::from_raw(CLIENT_ARROW),
        };
        let arrow = harness
            .world
            .spawn((in_scene, EntityKind(EntityCategory::Gadget)))
            .id();

        assert_eq!(harness.call(), ["0"]);
        assert_eq!(value(&harness, arrow, "SGV_C"), Some(4.0));
    }

    #[test]
    fn by_entity_id_sets_the_scene_entity() {
        let mut harness = Harness::new(&format!(
            "Record(context, ScriptLib.SetEntityServerGlobalValueByEntityId(context, {}, 'SGV_S', 2))",
            SCENE_ENTITY_ID.raw()
        ));
        assert_eq!(harness.call(), ["0"]);

        let scene = harness.scene();
        assert_eq!(value(&harness, scene, "SGV_S"), Some(2.0));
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
    fn team_calls_miss_a_player_standing_in_another_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetTeamServerGlobalValue(context, 1, 'SGV_T', 2))\n\
             Record(context, ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', 3))\n\
             Record(context, ScriptLib.GetTeamServerGlobalValue(context, 1, 'SGV_T'))",
        );
        let elsewhere = harness.other_scene();
        let team = harness.enter_owner_in(elsewhere);
        set_server_global_value(&mut harness.world, team, "SGV_T", 9.0);

        assert_eq!(harness.call(), ["-1", "-1", "0"]);
        assert_eq!(value(&harness, team, "SGV_T"), Some(9.0));
    }

    #[test]
    fn get_team_reads_the_held_value_back_and_0_on_any_miss() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetTeamServerGlobalValue(context, 1, 'SGV_T'))\n\
             ScriptLib.AddTeamServerGlobalValue(context, 1, 'SGV_T', 2.5)\n\
             Record(context, ScriptLib.GetTeamServerGlobalValue(context, 1, 'SGV_T'))\n\
             Record(context, ScriptLib.GetTeamServerGlobalValue(context, 2, 'SGV_T'))",
        );
        assert_eq!(harness.call(), ["0", "0", "0"]);

        harness.enter_owner();
        assert_eq!(harness.call(), ["0", "2.5", "0"]);
    }

    #[test]
    fn ability_float_getters_read_a_gadget_or_monster_of_the_named_group_and_0_on_a_miss() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 7, 2, 'SGV_A'))\n\
             Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 0, 2, 'SGV_A'))\n\
             Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 0, 2, 'SGV_B'))\n\
             Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 7, 1, 'SGV_A'))\n\
             Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 99, 2, 'SGV_A'))\n\
             Record(context, ScriptLib.GetGadgetAbilityFloatValue(context, 7, 0, 'SGV_A'))\n\
             Record(context, ScriptLib.GetMonsterAbilityFloatValue(context, 7, 1, 'SGV_A'))\n\
             Record(context, ScriptLib.GetMonsterAbilityFloatValue(context, 0, 2, 'SGV_A'))\n\
             Record(context, ScriptLib.GetMonsterAbilityFloatValue(context, 7, 0, 'SGV_A'))",
        );
        let gadget = harness.member(MemberKind::Gadget, 2);
        let monster = harness.member(MemberKind::Monster, 1);
        set_server_global_value(&mut harness.world, gadget, "SGV_A", 2.5);
        set_server_global_value(&mut harness.world, monster, "SGV_A", 4.0);

        assert_eq!(
            harness.call(),
            ["2.5", "2.5", "0", "0", "0", "0", "4", "0", "0"]
        );
    }

    #[test]
    fn get_team_ability_float_value_reads_the_team_entity_as_the_server_value_getter() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetTeamAbilityFloatValue(context, 1, 'SGV_T'))\n\
             Record(context, ScriptLib.GetTeamAbilityFloatValue(context, 2, 'SGV_T'))",
        );
        assert_eq!(harness.call(), ["0", "0"]);

        let team = harness.enter_owner();
        set_server_global_value(&mut harness.world, team, "SGV_T", 3.5);
        assert_eq!(harness.call(), ["3.5", "0"]);
    }

    #[test]
    fn uint_getters_cast_the_held_float_and_0_on_a_miss() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.GetGadgetAbilityUIntValue(context, 7, 2, 'SGV_A'))\n\
             Record(context, ScriptLib.GetGadgetAbilityUIntValue(context, 0, 2, 'SGV_N'))\n\
             Record(context, ScriptLib.GetGadgetAbilityUIntValue(context, 7, 1, 'SGV_A'))\n\
             Record(context, ScriptLib.GetTeamAbilityUIntValue(context, 1, 'SGV_T'))\n\
             Record(context, ScriptLib.GetTeamAbilityUIntValue(context, 2, 'SGV_T'))",
        );
        let gadget = harness.member(MemberKind::Gadget, 2);
        set_server_global_value(&mut harness.world, gadget, "SGV_A", 2.9);
        set_server_global_value(&mut harness.world, gadget, "SGV_N", -3.0);
        assert_eq!(harness.call(), ["2", "0", "0", "0", "0"]);

        let team = harness.enter_owner();
        set_server_global_value(&mut harness.world, team, "SGV_T", 7.5);
        assert_eq!(harness.call(), ["2", "0", "0", "7", "0"]);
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
