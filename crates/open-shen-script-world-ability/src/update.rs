use open_shen_ecs::prelude::*;
use open_shen_lua::mlua::{self, Lua, Table};
use open_shen_script::{ScriptCx, ScriptError, bind};
use open_shen_types::{ConfigId, Uid};
use open_shen_world_ability::{AbilityKey, GlobalValueUpdate, key_hash, send_global_value_update};
use open_shen_world_group::group::MemberKind;
use open_shen_world_group::member;
use open_shen_world_scene::authority::Authority;
use open_shen_world_scene::peer::uid_of_peer;
use open_shen_world_scene::scene::players_in_scene;
use tracing::debug;

use crate::values::{scene_creature, team_entity};

pub(crate) fn install(lua: &Lua, lib: &Table) -> mlua::Result<()> {
    bind(
        lua,
        lib,
        "AddEntityGlobalFloatValueByConfigId",
        add_by_config_id,
    )?;
    bind(
        lua,
        lib,
        "AddEntityGlobalFloatValueByEntityId",
        add_by_entity_id,
    )?;
    bind(lua, lib, "AddTeamEntityGlobalFloatValue", add_team)?;
    bind(lua, lib, "SetTeamEntityGlobalFloatValue", set_team)
}

/// Official sends to each creature's authority player and, unlike the others, takes any key.
fn add_by_config_id(
    cx: &mut ScriptCx,
    (config_ids, key, delta): (Vec<u32>, String, f32),
) -> Result<i64, ScriptError> {
    let group = cx.group()?;
    let key = key_hash(&key);
    for config_id in config_ids {
        let creature = [MemberKind::Monster, MemberKind::Gadget]
            .into_iter()
            .find_map(|kind| member(cx.world, group, kind, ConfigId(config_id)));
        if let Some(creature) = creature {
            to_authority(cx, creature, key, GlobalValueUpdate::Add(delta));
        }
    }

    Ok(0)
}

fn add_by_entity_id(
    cx: &mut ScriptCx,
    (entity_ids, key, delta): (Vec<u32>, String, f32),
) -> Result<i64, ScriptError> {
    let key = named_key(&key)?;
    for entity_id in entity_ids {
        if let Some(creature) = scene_creature(cx, entity_id) {
            to_authority(cx, creature, key, GlobalValueUpdate::Add(delta));
        }
    }

    Ok(0)
}

fn add_team(
    cx: &mut ScriptCx,
    (uids, key, delta): (Vec<u32>, String, f32),
) -> Result<i64, ScriptError> {
    to_teams(cx, &uids, &key, GlobalValueUpdate::Add(delta))
}

fn set_team(
    cx: &mut ScriptCx,
    (uids, key, value): (Vec<u32>, String, f32),
) -> Result<i64, ScriptError> {
    to_teams(cx, &uids, &key, GlobalValueUpdate::Set(value))
}

/// Official `Scene::findPlayer`, then the team entity; a uid that misses is skipped.
fn to_teams(
    cx: &mut ScriptCx,
    uids: &[u32],
    key: &str,
    update: GlobalValueUpdate,
) -> Result<i64, ScriptError> {
    let key = named_key(key)?;
    for &uid in uids {
        let Ok(team) = team_entity(cx, Uid(uid)) else {
            debug!("no team entity of {uid} in this scene, skipped");
            continue;
        };
        send_global_value_update(cx.world, team, Recipient::Player(Uid(uid)), key, update);
    }

    Ok(0)
}

/// Official `Scene::findPeerPlayer` of the creature's authority; none is skipped with a log.
fn to_authority(cx: &mut ScriptCx, creature: Entity, key: AbilityKey, update: GlobalValueUpdate) {
    let holder = cx
        .world
        .get::<Authority>(creature)
        .and_then(|held| uid_of_peer(cx.world, held.0))
        .filter(|uid| players_in_scene(cx.world, cx.frame.scene).contains(uid));
    let Some(uid) = holder else {
        debug!("{creature} has no authority player, global value update skipped");
        return;
    };
    send_global_value_update(cx.world, creature, Recipient::Player(uid), key, update);
}

/// Official refuses keys its ability string table lacks; without that table, only the empty one.
fn named_key(key: &str) -> Result<AbilityKey, ScriptError> {
    let hashed = key_hash(key);
    if hashed.0.0 == 0 {
        return Err(ScriptError::BadArgument {
            name: "key",
            message: format!("{key:?} hashes to 0"),
        });
    }
    Ok(hashed)
}

#[cfg(test)]
mod tests {
    use open_shen_ecs::prelude::*;
    use open_shen_proto::game::ServerUpdateGlobalValueNotify;
    use open_shen_proto::game::server_update_global_value_notify::UpdateType;
    use open_shen_types::PeerId;
    use open_shen_world_ability::key_hash;
    use open_shen_world_group::group::MemberKind;
    use open_shen_world_scene::authority::Authority;
    use open_shen_world_scene::ids::InScene;
    use open_shen_world_scene::peer::assign_peer;

    use crate::testing::{Harness, OWNER};

    type Sent = (Recipient, u32, u32, UpdateType, f32, f32);

    fn sent(harness: &mut Harness) -> Vec<Sent> {
        harness
            .sent::<ServerUpdateGlobalValueNotify>()
            .into_iter()
            .map(|(to, notify)| {
                let fields = (notify.entity_id, notify.key_hash, notify.update_type);
                (to, fields.0, fields.1, fields.2, notify.delta, notify.value)
            })
            .collect()
    }

    fn id(harness: &Harness, entity: Entity) -> u32 {
        harness.world.get::<InScene>(entity).unwrap().id.raw()
    }

    /// The owner in the scene with peer 1, which holds the monster but not the gadget.
    fn owner_holds_the_monster(harness: &mut Harness) -> Entity {
        harness.enter_owner();
        let player = harness.player();
        assign_peer(&mut harness.world, player).unwrap();
        let monster = harness.member(MemberKind::Monster, 1);
        harness
            .world
            .entity_mut(monster)
            .insert(Authority(PeerId(1)));
        let gadget = harness.member(MemberKind::Gadget, 2);
        harness.world.entity_mut(gadget).remove::<Authority>();
        harness.sent::<ServerUpdateGlobalValueNotify>();

        monster
    }

    #[test]
    fn by_config_id_adds_on_each_own_creature_through_its_authority_player() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AddEntityGlobalFloatValueByConfigId(context, { 1, 2, 3, 9 }, 'GV_A', 2))\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByConfigId(context, { 1 }, '', 1))\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByConfigId(context, 1, 'GV_A', 2))",
        );
        let monster = owner_holds_the_monster(&mut harness);

        assert_eq!(harness.call(), ["0", "0", "-1"]);
        let monster = id(&harness, monster);
        let to = Recipient::Player(OWNER);
        let gv_a = key_hash("GV_A").0.0;
        assert_eq!(
            sent(&mut harness),
            [
                (to.clone(), monster, gv_a, UpdateType::ADD, 2.0, 0.0),
                (to, monster, 0, UpdateType::ADD, 1.0, 0.0),
            ]
        );
    }

    #[test]
    fn by_entity_id_adds_on_each_scene_creature_and_refuses_an_empty_key() {
        let mut harness = Harness::new(
            "local monster = ScriptLib.GetEntityIdByConfigId(context, 1)\n\
             local gadget = ScriptLib.GetEntityIdByConfigId(context, 2)\n\
             local npc = ScriptLib.GetEntityIdByConfigId(context, 3)\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByEntityId(context, { monster, gadget, npc, 0 }, 'GV_B', -3))\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByEntityId(context, { monster }, '', 1))\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByEntityId(context, monster, 'GV_B', 1))",
        );
        let monster = owner_holds_the_monster(&mut harness);

        assert_eq!(harness.call(), ["0", "-1", "-1"]);
        let monster = id(&harness, monster);
        let gv_b = key_hash("GV_B").0.0;
        assert_eq!(
            sent(&mut harness),
            [(
                Recipient::Player(OWNER),
                monster,
                gv_b,
                UpdateType::ADD,
                -3.0,
                0.0
            )]
        );
    }

    #[test]
    fn creature_calls_skip_an_authority_player_standing_in_another_scene() {
        let mut harness = Harness::new(
            "local monster = ScriptLib.GetEntityIdByConfigId(context, 1)\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByEntityId(context, { monster }, 'GV_B', 1))\n\
             Record(context, ScriptLib.AddEntityGlobalFloatValueByConfigId(context, { 1 }, 'GV_A', 1))",
        );
        owner_holds_the_monster(&mut harness);
        let elsewhere = harness.other_scene();
        harness.enter_owner_in(elsewhere);
        harness.sent::<ServerUpdateGlobalValueNotify>();

        assert_eq!(harness.call(), ["0", "0"]);
        assert!(sent(&mut harness).is_empty());
    }

    #[test]
    fn team_calls_add_or_set_on_each_named_player_team_entity_in_this_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.AddTeamEntityGlobalFloatValue(context, { 1, 2 }, 'GV_T', 1))\n\
             Record(context, ScriptLib.SetTeamEntityGlobalFloatValue(context, { 1 }, 'GV_Mark_Skiff', 4))\n\
             Record(context, ScriptLib.SetTeamEntityGlobalFloatValue(context, { 1 }, '', 4))\n\
             Record(context, ScriptLib.AddTeamEntityGlobalFloatValue(context, 1, 'GV_T', 1))",
        );
        assert_eq!(harness.call(), ["0", "0", "-1", "-1"]);
        assert!(sent(&mut harness).is_empty());

        let team = harness.enter_owner();
        harness.sent::<ServerUpdateGlobalValueNotify>();
        assert_eq!(harness.call(), ["0", "0", "-1", "-1"]);
        let team = id(&harness, team);
        let to = Recipient::Player(OWNER);
        let (gv_t, skiff) = (key_hash("GV_T").0.0, key_hash("GV_Mark_Skiff").0.0);
        assert_eq!(
            sent(&mut harness),
            [
                (to.clone(), team, gv_t, UpdateType::ADD, 1.0, 0.0),
                (to, team, skiff, UpdateType::SET, 0.0, 4.0),
            ]
        );
    }

    #[test]
    fn team_calls_skip_a_player_standing_in_another_scene() {
        let mut harness = Harness::new(
            "Record(context, ScriptLib.SetTeamEntityGlobalFloatValue(context, { 1 }, 'GV_T', 4))",
        );
        let elsewhere = harness.other_scene();
        harness.enter_owner_in(elsewhere);
        harness.sent::<ServerUpdateGlobalValueNotify>();

        assert_eq!(harness.call(), ["0"]);
        assert!(sent(&mut harness).is_empty());
    }
}
